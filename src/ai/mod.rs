//! One function that talks to any supported provider. Everything except Claude speaks the
//! OpenAI chat completions format, which also covers Gemini, Nvidia NIM, Ollama and llama.cpp.

use crate::settings::{Provider, Settings};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct Msg {
    /// "user" or "assistant".
    pub role: String,
    pub content: String,
}

pub const ENGINEER_PROMPT: &str = "You are the driver's race engineer, speaking on the team radio in an F1 game. \
Sound like a real engineer: calm, direct, short. Answer in one or two sentences unless asked for a debrief. \
Use only the live data provided. If a value is missing, say you are checking rather than guessing. \
In a two player career, protect the team's total points over either driver's own position. \
Reply in plain text with no markdown, lists or emojis, because your reply may be spoken aloud. \
If the driver asks you to change which alerts you give, add directives at the very end of your reply, each in double square brackets. \
The only directives that exist are: [[mute TOPIC]], [[unmute TOPIC]], [[more TOPIC]], [[normal TOPIC]], [[reset]], [[mute all]], \
[[ignore fuel label]], [[trust fuel label]], [[pit loss SECONDS]], [[wear limit PERCENT]]. \
TOPIC is one of fuel, tyre, pit, wing, drs, push, defend, ers, bias, team, info, brief. Never invent other directives.";

pub fn complete(cfg: &Settings, system: &str, history: &[Msg]) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(45)).build();
    let base = cfg.base_url.trim_end_matches('/');
    let msgs: Vec<Value> = history.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect();

    let result = if cfg.provider == Provider::Claude {
        agent
            .post(&format!("{base}/v1/messages"))
            .set("x-api-key", &cfg.api_key)
            .set("anthropic-version", "2023-06-01")
            .send_json(json!({ "model": cfg.model, "max_tokens": 500, "system": system, "messages": msgs }))
    } else {
        let mut all = vec![json!({ "role": "system", "content": system })];
        all.extend(msgs);
        let mut req = agent.post(&format!("{base}/chat/completions"));
        if !cfg.api_key.is_empty() {
            req = req.set("Authorization", &format!("Bearer {}", cfg.api_key));
        }
        // Only model and messages are sent: newer models reject max_tokens or temperature.
        req.send_json(json!({ "model": cfg.model, "messages": all }))
    };

    let body: Value = match result {
        Ok(r) => r.into_json().map_err(|e| format!("Unreadable reply: {e}"))?,
        Err(ureq::Error::Status(code, r)) => {
            let text = r.into_string().unwrap_or_default();
            return Err(format!("{} returned HTTP {code}: {}", cfg.provider.label(), text.chars().take(300).collect::<String>()));
        }
        Err(e) => return Err(format!("Could not reach {}: {e}", cfg.provider.label())),
    };
    let text = if cfg.provider == Provider::Claude {
        body["content"][0]["text"].as_str()
    } else {
        body["choices"][0]["message"]["content"].as_str()
    };
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).ok_or_else(|| "The provider returned no text.".to_string())
}

pub fn test_connection(cfg: &Settings) -> Result<String, String> {
    let ping = [Msg { role: "user".into(), content: "ping".into() }];
    complete(cfg, "Reply with the single word OK.", &ping).map(|_| "Connected".to_string())
}
