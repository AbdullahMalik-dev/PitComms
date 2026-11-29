use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameMode {
    SinglePlayer,
    Multiplayer,
    RankedMultiplayer,
    Career,
    DriverCareer,
    TwoPlayerCareer,
}

impl GameMode {
    pub const ALL: [GameMode; 6] = [
        GameMode::SinglePlayer,
        GameMode::Multiplayer,
        GameMode::RankedMultiplayer,
        GameMode::Career,
        GameMode::DriverCareer,
        GameMode::TwoPlayerCareer,
    ];
    pub fn label(self) -> &'static str {
        match self {
            GameMode::SinglePlayer => "Single player",
            GameMode::Multiplayer => "Multiplayer",
            GameMode::RankedMultiplayer => "Ranked multiplayer",
            GameMode::Career => "Career",
            GameMode::DriverCareer => "Driver career",
            GameMode::TwoPlayerCareer => "Two player career",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Claude,
    OpenAi,
    Nvidia,
    Gemini,
    Ollama,
    LlamaCpp,
}

impl Provider {
    pub const ALL: [Provider; 6] = [Provider::Claude, Provider::OpenAi, Provider::Nvidia, Provider::Gemini, Provider::Ollama, Provider::LlamaCpp];
    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude (Anthropic)",
            Provider::OpenAi => "OpenAI",
            Provider::Nvidia => "Nvidia NIM",
            Provider::Gemini => "Gemini (Google)",
            Provider::Ollama => "Ollama (local)",
            Provider::LlamaCpp => "llama.cpp server (local)",
        }
    }
    pub fn default_base_url(self) -> &'static str {
        match self {
            Provider::Claude => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Nvidia => "https://integrate.api.nvidia.com/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::Ollama => "http://localhost:11434/v1",
            Provider::LlamaCpp => "http://localhost:8080/v1",
        }
    }
    /// Starting suggestions only. Model names change often, so the field is always editable.
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Claude => "claude-sonnet-5-5",
            Provider::OpenAi => "gpt-4o-mini",
            Provider::Nvidia => "meta/llama-3.1-70b-instruct",
            Provider::Gemini => "gemini-2.5-flash",
            Provider::Ollama => "llama3.1",
            Provider::LlamaCpp => "local",
        }
    }
    pub fn needs_key(self) -> bool {
        !matches!(self, Provider::Ollama | Provider::LlamaCpp)
    }
}

/// Every field has a default, so adding a field later never breaks an existing config file.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub setup_done: bool,
    pub udp_port: u16,
    pub mode: GameMode,
    pub provider: Provider,
    /// Stored in plain text in the config file. Move to Windows Credential Manager before release.
    pub api_key: String,
    pub base_url: String,
    pub model: String,

    pub tts_enabled: bool,
    pub beep_brake: bool,
    pub beep_steer: bool,
    pub beep_throttle: bool,
    pub beep_volume: f32,
    /// Seconds before the reference point at which each beep sounds.
    pub cue_lead_brake: f32,
    pub cue_lead_steer: f32,
    pub cue_lead_throttle: f32,
    pub radio_ptt: bool,
    pub pit_advice: bool,
    pub chat_enabled: bool,
    pub overlays: bool,

    /// Tyre wear, percent, at which the pit advisor treats a tyre as finished.
    pub wear_limit: f32,
    /// Time lost in a normal pit stop, seconds.
    pub pit_loss_s: f32,
}

impl Default for Settings {
    fn default() -> Self {
        let p = Provider::Claude;
        Self {
            setup_done: false,
            udp_port: 20777,
            mode: GameMode::SinglePlayer,
            provider: p,
            api_key: String::new(),
            base_url: p.default_base_url().into(),
            model: p.default_model().into(),
            tts_enabled: true,
            beep_brake: false,
            beep_steer: false,
            beep_throttle: false,
            beep_volume: 0.3,
            cue_lead_brake: 0.25,
            cue_lead_steer: 0.20,
            cue_lead_throttle: 0.15,
            radio_ptt: true,
            pit_advice: true,
            chat_enabled: true,
            overlays: false,
            wear_limit: 70.0,
            pit_loss_s: 22.0,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        match std::env::var_os("APPDATA") {
            Some(d) => PathBuf::from(d).join("Pitcomms").join("config.json"),
            None => PathBuf::from("config.json"),
        }
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn use_provider_defaults(&mut self, p: Provider) {
        self.provider = p;
        self.base_url = p.default_base_url().into();
        self.model = p.default_model().into();
    }
}
