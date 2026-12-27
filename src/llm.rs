//! One streaming DeepSeek chat completion (OpenAI-compatible), with tool-call
//! accumulation. Blocking (ureq); call from a background thread.

use crate::config::API_URL;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

pub struct Turn {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub total_tokens: u32,
    pub finish: String,
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    usage: Option<Usage>,
}
#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}
#[derive(Deserialize, Default)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCallDelta>>,
}
#[derive(Deserialize)]
struct ToolCallDelta {
    #[serde(default)]
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<FnDelta>,
}
#[derive(Deserialize)]
struct FnDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}
#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    total_tokens: u32,
}

#[allow(clippy::too_many_arguments)]
pub fn complete(
    agent: &ureq::Agent,
    key: &str,
    model: &str,
    messages: &serde_json::Value,
    tools: Option<&serde_json::Value>,
    temperature: f32,
    max_tokens: u32,
    cancel: &Arc<AtomicBool>,
    mut on_token: impl FnMut(&str),
    mut on_reasoning: impl FnMut(&str),
) -> Result<Turn, String> {
    let mut body = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true}
    });
    // deepseek-reasoner ignores temperature; only send it for chat models.
    if !model.contains("reasoner") {
        body["temperature"] = serde_json::json!(temperature);
    }
    if max_tokens > 0 {
        body["max_tokens"] = serde_json::json!(max_tokens);
    }
    if let Some(t) = tools {
        body["tools"] = t.clone();
        body["tool_choice"] = serde_json::Value::String("auto".into());
    }

    let resp = agent
        .post(API_URL)
        .set("Authorization", &format!("Bearer {key}"))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string());

    use std::io::{BufRead, BufReader};
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let b = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&b)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(|m| m.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or(b);
            return Err(format!("HTTP {code}: {msg}"));
        }
        Err(e) => return Err(format!("network error: {e}")),
    };

    let reader = BufReader::new(resp.into_reader());
    let mut content = String::new();
    let mut tcs: Vec<ToolCall> = Vec::new();
    let mut total = 0u32;
    let mut finish = String::new();

    for line in reader.lines() {
        if cancel.load(Ordering::SeqCst) {
            finish = "cancel".into();
            break;
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => return Err(format!("stream read error: {e}")),
        };
        let data = match line.strip_prefix("data:") {
            Some(d) => d.trim(),
            None => continue,
        };
        if data.is_empty() {
            continue;
        }
        if data == "[DONE]" {
            break;
        }
        let chunk: Chunk = match serde_json::from_str(data) {
            Ok(c) => c,
            Err(_) => continue,
        };
        if let Some(u) = chunk.usage {
            if u.total_tokens > 0 {
                total = u.total_tokens;
            }
        }
        if let Some(ch) = chunk.choices.into_iter().next() {
            if let Some(fr) = ch.finish_reason {
                finish = fr;
            }
            if let Some(rc) = ch.delta.reasoning_content {
                if !rc.is_empty() {
                    on_reasoning(&rc);
                }
            }
            if let Some(txt) = ch.delta.content {
                if !txt.is_empty() {
                    on_token(&txt);
                    content.push_str(&txt);
                }
            }
            if let Some(tds) = ch.delta.tool_calls {
                for td in tds {
                    while tcs.len() <= td.index {
                        tcs.push(ToolCall {
                            id: String::new(),
                            name: String::new(),
                            arguments: String::new(),
                        });
                    }
                    let slot = &mut tcs[td.index];
                    if let Some(id) = td.id {
                        if !id.is_empty() {
                            slot.id = id;
                        }
                    }
                    if let Some(f) = td.function {
                        if let Some(n) = f.name {
                            if !n.is_empty() {
                                slot.name = n;
                            }
                        }
                        if let Some(a) = f.arguments {
                            slot.arguments.push_str(&a);
                        }
                    }
                }
            }
        }
    }

    Ok(Turn {
        content,
        tool_calls: tcs,
        total_tokens: total,
        finish,
    })
}
