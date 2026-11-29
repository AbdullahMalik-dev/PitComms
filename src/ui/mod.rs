pub mod graph;
pub mod theme;

use crate::ai::{self, Msg};
use crate::engineer::pit::{PitAdvice, Urgency};
use crate::engineer::{self, phrases, AudioCmd, EngineerView};
use crate::settings::{GameMode, Provider, Settings};
use crate::state::GameState;
use eframe::egui::{self, Color32, RichText};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use theme::*;

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Connect,
    Setup,
    Main,
}

type Reply = Receiver<Result<String, String>>;

pub struct App {
    state: Arc<Mutex<GameState>>,
    settings: Arc<Mutex<Settings>>,
    view: Arc<Mutex<EngineerView>>,
    audio: Sender<AudioCmd>,
    game_open: Arc<AtomicBool>,
    listen_error: Option<String>,
    capture: crate::telemetry::CaptureCtl,
    controls: Arc<Mutex<engineer::control::Controls>>,
    capture_msg: Option<String>,
    cfg: Settings,
    dirty: bool,
    screen: Screen,
    show_settings: bool,
    test_rx: Option<Reply>,
    test_msg: Option<Result<String, String>>,
    chat: Vec<Msg>,
    chat_input: String,
    chat_rx: Option<Reply>,
    chat_err: Option<String>,
    radio_mode: bool,
    speak_replies: bool,
    cmp_idx: usize,
    show_markers: bool,
}

impl App {
    pub fn new(
        state: Arc<Mutex<GameState>>,
        settings: Arc<Mutex<Settings>>,
        view: Arc<Mutex<EngineerView>>,
        audio: Sender<AudioCmd>,
        game_open: Arc<AtomicBool>,
        listen_error: Option<String>,
        capture: crate::telemetry::CaptureCtl,
        controls: Arc<Mutex<engineer::control::Controls>>,
    ) -> Self {
        let cfg = settings.lock().map(|s| s.clone()).unwrap_or_default();
        Self {
            state,
            settings,
            view,
            audio,
            game_open,
            listen_error,
            capture,
            controls,
            capture_msg: None,
            cfg,
            dirty: false,
            screen: Screen::Connect,
            show_settings: false,
            test_rx: None,
            test_msg: None,
            chat: Vec::new(),
            chat_input: String::new(),
            chat_rx: None,
            chat_err: None,
            radio_mode: false,
            speak_replies: true,
            cmp_idx: 0,
            show_markers: true,
        }
    }

    fn poll_background(&mut self) {
        if let Some(r) = self.test_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.test_msg = Some(r);
            self.test_rx = None;
        }
        if let Some(r) = self.chat_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.chat_rx = None;
            match r {
                Ok(text) => {
                    // The provider may append directives such as [[mute fuel]]. Only the fixed
                    // command set is accepted, and the directive text is never shown.
                    let (mut text, cmds) = engineer::control::extract_directives(&text);
                    for c in cmds {
                        let conf = self.apply_command(c);
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(&conf);
                    }
                    if (self.speak_replies || self.radio_mode) && self.cfg.tts_enabled {
                        let _ = self.audio.send(AudioCmd::Speak { text: text.clone(), urgent: false });
                    }
                    self.chat.push(Msg { role: "assistant".into(), content: text });
                    self.chat_err = None;
                }
                Err(e) => self.chat_err = Some(e),
            }
        }
    }

    fn sync_settings(&mut self) {
        if self.dirty {
            self.dirty = false;
            if let Ok(mut s) = self.settings.lock() {
                *s = self.cfg.clone();
            }
            self.cfg.save();
        }
    }

    // ----- screens -----

    fn connect_screen(&mut self, ctx: &egui::Context, snap: &GameState) {
        let mut next: Option<Screen> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(24.0);
            ui.heading("Pitcomms");
            ui.label(RichText::new("Race engineer for F1 25 and F1 26").color(MUTED));
            ui.add_space(16.0);
            status_row(ui, self.game_open.load(Ordering::Relaxed), "Game", "F1 process detected");
            match &self.listen_error {
                Some(e) => {
                    ui.label(RichText::new(e).color(DANGER));
                }
                None => status_row(ui, true, "Listener", &format!("listening on UDP port {}", self.cfg.udp_port)),
            }
            status_row(ui, snap.connected(), "Telemetry", &format!("{} packets received", snap.packets));
            if snap.connected() && snap.layout_warning {
                ui.label(RichText::new("Packet layout differs from F1 25. Set UDP Format to match your game, otherwise some values may be wrong.").color(WARN));
            }
            if snap.connected() && !snap.unsupported.is_empty() {
                ui.label(RichText::new(format!("Some packet types were too small to read: {:?}", snap.unsupported)).color(WARN));
            }
            ui.add_space(16.0);
            ui.label(RichText::new("In the game, open Settings, Telemetry Settings and set:").strong());
            for line in [
                "UDP Telemetry: On",
                "UDP Broadcast Mode: Off",
                "UDP IP Address: 127.0.0.1 (the PC running this app; on console use this PC's local IP)",
                "UDP Port: same as above",
                "UDP Send Rate: 20 Hz or 60 Hz",
                "UDP Format: 2026 for F1 26, 2025 for F1 25",
            ] {
                ui.label(format!("   {line}"));
            }
            ui.add_space(16.0);
            if snap.connected() {
                next = Some(if self.cfg.setup_done { Screen::Main } else { Screen::Setup });
            } else if ui.button("Continue without the game").clicked() {
                next = Some(if self.cfg.setup_done { Screen::Main } else { Screen::Setup });
            }
        });
        if let Some(s) = next {
            self.screen = s;
        }
    }

    fn setup_screen(&mut self, ctx: &egui::Context) {
        let mut finish = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(24.0);
            ui.heading("Engineer setup");
            ui.label(RichText::new("Choose the AI provider for chat and radio replies. Pit calls and lap analysis work without one.").color(MUTED));
            ui.add_space(12.0);
            if self.provider_form(ui) {
                self.test_msg = None;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Session type");
                self.mode_combo(ui);
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if self.test_rx.is_some() {
                    ui.add_enabled(false, egui::Button::new("Testing"));
                } else if ui.button("Test connection").clicked() {
                    let (tx, rx) = channel();
                    let cfg = self.cfg.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(ai::test_connection(&cfg));
                    });
                    self.test_rx = Some(rx);
                }
                match &self.test_msg {
                    Some(Ok(m)) => ui.label(RichText::new(m).color(OK)),
                    Some(Err(e)) => ui.label(RichText::new(e).color(DANGER)),
                    None => ui.label(""),
                };
            });
            ui.add_space(12.0);
            if ui.button(RichText::new("Save and continue").strong()).clicked() {
                finish = true;
            }
        });
        if finish {
            self.cfg.setup_done = true;
            self.dirty = true;
            self.screen = Screen::Main;
        }
    }

    fn main_screen(&mut self, ctx: &egui::Context, snap: &GameState, view: &EngineerView) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Pitcomms");
                if snap.connected() {
                    ui.label(RichText::new("Telemetry connected").color(OK));
                } else {
                    ui.label(RichText::new("Waiting for telemetry").color(WARN));
                }
                let l = snap.laps[snap.me()];
                ui.label(RichText::new(format!(
                    "{}   {}   Lap {}/{}   P{}",
                    engineer::session_name(snap.session.session_type),
                    crate::telemetry::tracks::name(snap.session.track_id),
                    l.lap_num,
                    snap.session.total_laps,
                    l.position
                )).monospace());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Settings").clicked() {
                        self.show_settings = !self.show_settings;
                    }
                    self.record_button(ui);
                    if ui.button("Clear logs").clicked() {
                        self.clear_logs();
                    }
                    ui.label(RichText::new(self.cfg.mode.label()).color(MUTED));
                });
            });
        });

        egui::SidePanel::left("telemetry").exact_width(300.0).show(ctx, |ui| telemetry_panel(ui, snap, view));

        if self.cfg.chat_enabled {
            let mut send: Option<String> = None;
            egui::SidePanel::right("chat").exact_width(380.0).show(ctx, |ui| send = self.chat_panel(ui));
            if let Some(text) = send {
                self.send_chat(text, snap, view);
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(RichText::new(engineer::session_focus(snap.session.session_type)).color(MUTED));
                if self.cfg.pit_advice && !engineer::strategy::is_race(snap) {
                    ui.label(RichText::new("Pit advisor: pit calls are only given in a race.").color(MUTED));
                }
                if self.cfg.pit_advice && engineer::strategy::is_race(snap) {
                    let two = self.cfg.mode == GameMode::TwoPlayerCareer && snap.secondary.is_some();
                    for (k, adv) in view.pit.iter().enumerate() {
                        if k == 1 && !two {
                            continue;
                        }
                        let title = if two { if k == 0 { "Pit advisor, driver one" } else { "Pit advisor, driver two" } } else { "Pit advisor" };
                        match adv {
                            Some(a) => pit_card(ui, title, a),
                            None => {
                                ui.label(RichText::new(format!("{title}: waiting for lap data")).color(MUTED));
                            }
                        }
                    }
                }
                if !view.team_text.is_empty() && self.cfg.mode == GameMode::TwoPlayerCareer {
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Team").strong());
                        ui.label(&view.team_text);
                    });
                }
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Lap review").strong());
                    let best = view.best_ms.map_or("none yet".to_string(), engineer::fmt_lap);
                    ui.label(RichText::new(format!("Clean laps recorded {}   Best {}   Cue points {}", view.laps_recorded, best, view.cue_count)).color(MUTED));
                    if view.findings.is_empty() {
                        ui.label("Drive one or two clean laps in practice, qualifying or time trial and the engineer will review them here.");
                    }
                    for f in &view.findings {
                        let col = match f.severity { 3 => DANGER, 2 => WARN, _ => TEXT };
                        ui.label(RichText::new(&f.text).color(col));
                    }
                });
                self.lap_graphs(ui, view);
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Radio").strong());
                    egui::ScrollArea::vertical().max_height(260.0).stick_to_bottom(true).show(ui, |ui| {
                        if view.log.is_empty() {
                            ui.label(RichText::new("No calls yet.").color(MUTED));
                        }
                        for line in &view.log {
                            ui.label(line);
                        }
                    });
                });
            });
        });
    }

    fn apply_command(&mut self, c: engineer::control::Command) -> String {
        self.controls.lock().map(|mut ctl| ctl.apply(c)).unwrap_or_else(|_| "Could not change that right now.".to_string())
    }

    /// Clears the radio log, lap findings and chat. Saved laps are not touched.
    fn clear_logs(&mut self) {
        if let Ok(mut v) = self.view.lock() {
            v.log.clear();
            v.findings.clear();
        }
        self.chat.clear();
        self.chat_err = None;
        self.capture_msg = None;
    }

    fn record_button(&mut self, ui: &mut egui::Ui) {
        if self.capture.is_on() {
            ui.label(RichText::new(format!("Recording {} packets", self.capture.packets())).color(DANGER));
            if ui.button("Stop recording").clicked() {
                let n = self.capture.stop().unwrap_or(0);
                let p = self.capture.last_path().map(|p| p.display().to_string()).unwrap_or_default();
                self.capture_msg = Some(format!("Saved {n} packets to {p}"));
            }
        } else {
            if ui.button("Record session").clicked() {
                self.capture_msg = Some(match self.capture.start() {
                    Ok(p) => format!("Recording to {}", p.display()),
                    Err(e) => e,
                });
            }
        }
        if let Some(m) = &self.capture_msg {
            ui.label(RichText::new(m).color(MUTED));
        }
    }

    fn lap_graphs(&mut self, ui: &mut egui::Ui, view: &EngineerView) {
        use crate::engineer::cues::CueKind;
        use graph::{plot, range_of, Marker, Trace};
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("Lap graphs, {}", if view.track_name.is_empty() { "track not known yet" } else { &view.track_name })).strong());
            let best = view.stored_best_ms.map_or("none".to_string(), engineer::fmt_lap);
            let last = if view.last_lap_ms > 0 { engineer::fmt_lap(view.last_lap_ms) } else { "none".to_string() };
            ui.label(RichText::new(format!("Last clean lap {last}   Best on this track {best}")).color(MUTED));
            if view.compares.is_empty() {
                ui.label("Complete two clean laps on a track to compare against your best. Every clean lap is saved per track.");
                if let Some(d) = &view.refs_dir {
                    ui.label(RichText::new(format!("To compare with another lap (a record lap, a friend), put a CSV with columns dist,speed,throttle,brake,steer in {}. Restart the app after adding one.", d.display())).color(MUTED));
                }
                return;
            }
            self.cmp_idx = self.cmp_idx.min(view.compares.len() - 1);
            ui.horizontal(|ui| {
                ui.label("Compare last lap with");
                egui::ComboBox::from_id_salt("cmp").selected_text(&view.compares[self.cmp_idx].0).show_ui(ui, |ui| {
                    for (i, (name, _)) in view.compares.iter().enumerate() {
                        ui.selectable_value(&mut self.cmp_idx, i, name);
                    }
                });
                ui.checkbox(&mut self.show_markers, "Show where beeps fired");
            });
            let c = &view.compares[self.cmp_idx].1;
            let sign = if c.final_delta_s >= 0.0 { "slower" } else { "faster" };
            ui.label(format!("Last lap was {:.3} s {sign} than {}.", c.final_delta_s.abs(), view.compares[self.cmp_idx].0.to_lowercase()));
            let turns: Vec<(f32, String)> = c.turns.iter().map(|t| (t.start_m + 30.0, format!("T{}", t.turn))).collect();
            let marks = |kind: CueKind, col: Color32| -> Vec<Marker> {
                if !self.show_markers {
                    return Vec::new();
                }
                view.fired.iter().filter(|f| f.1 == kind).map(|f| Marker { dist: f.0, color: col }).collect()
            };
            let (cur_c, ref_c) = (ACCENT, WARN);
            let sp = range_of(&[&c.cur.speed, &c.reference.speed], 5.0);
            plot(ui, "Speed, km/h", 140.0, &c.grid, &[Trace { label: "last lap", values: &c.cur.speed, color: cur_c }, Trace { label: "reference", values: &c.reference.speed, color: ref_c }], sp, &[], &turns);
            plot(ui, "Brake. Red marks are where the brake beep fired.", 110.0, &c.grid, &[Trace { label: "last lap", values: &c.cur.brake, color: cur_c }, Trace { label: "reference", values: &c.reference.brake, color: ref_c }], (0.0, 1.0), &marks(CueKind::Brake, DANGER), &turns);
            plot(ui, "Throttle. Green marks are where the throttle beep fired.", 110.0, &c.grid, &[Trace { label: "last lap", values: &c.cur.throttle, color: cur_c }, Trace { label: "reference", values: &c.reference.throttle, color: ref_c }], (0.0, 1.0), &marks(CueKind::Throttle, OK), &turns);
            plot(ui, "Steering. White marks are where the steer beep fired.", 110.0, &c.grid, &[Trace { label: "last lap", values: &c.cur.steer, color: cur_c }, Trace { label: "reference", values: &c.reference.steer, color: ref_c }], (-1.0, 1.0), &marks(CueKind::Steer, TEXT), &turns);
            let dr = range_of(&[&c.delta], 0.1);
            plot(ui, "Time delta, seconds. Above zero means behind the reference.", 110.0, &c.grid, &[Trace { label: "delta", values: &c.delta, color: cur_c }], (dr.0.min(-0.2), dr.1.max(0.2)), &[], &turns);
            if let Some(off) = &c.line_offset {
                let r = range_of(&[off], 0.5);
                plot(ui, "Racing line. Metres from the reference line, above zero is to its right.", 110.0, &c.grid, &[Trace { label: "offset", values: off, color: cur_c }], (r.0.min(-1.0), r.1.max(1.0)), &[], &turns);
            } else {
                ui.label(RichText::new("No racing line comparison: this lap or the reference has no position data.").color(MUTED));
            }
            ui.label(RichText::new("A beep is accurate when its mark sits just before the reference line rises (brake, throttle) or moves (steering). Adjust the lead times in Settings if marks are consistently early or late.").color(MUTED));
        });
    }

    fn chat_panel(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut send: Option<String> = None;
        ui.heading("Engineer chat");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.speak_replies, "Speak replies");
            if self.cfg.radio_ptt {
                ui.checkbox(&mut self.radio_mode, "Radio mode");
            }
        });
        if self.cfg.radio_ptt && self.radio_mode {
            ui.label(RichText::new("Voice input is not built yet. Type your radio message; the engineer answers by voice.").color(MUTED));
        }
        ui.horizontal_wrapped(|ui| {
            for (label, text) in [
                ("Debrief", "Give me a short debrief of this session so far: what went well, what cost time, and what to change."),
                ("Tyres", "How are my tyres and when should I box?"),
                ("Setup", "Based on the lap findings, what should I change in the car setup or brake bias?"),
            ] {
                if ui.button(label).clicked() {
                    send = Some(text.to_string());
                }
            }
        });
        ui.separator();
        let input_h = 40.0;
        egui::ScrollArea::vertical().max_height((ui.available_height() - input_h - 40.0).max(80.0)).stick_to_bottom(true).show(ui, |ui| {
            for m in &self.chat {
                let (who, col) = if m.role == "user" { ("You", ACCENT) } else { ("Engineer", OK) };
                ui.label(RichText::new(who).color(col).strong());
                ui.label(&m.content);
                ui.add_space(4.0);
            }
            if self.chat_rx.is_some() {
                ui.label(RichText::new("The engineer is checking...").color(MUTED));
            }
            if let Some(e) = &self.chat_err {
                ui.label(RichText::new(e).color(DANGER));
            }
            if self.chat.is_empty() && self.chat_rx.is_none() {
                ui.label(RichText::new("Ask about the race, the car, or your last laps.").color(MUTED));
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 80.0).max(120.0);
            let r = ui.add(egui::TextEdit::singleline(&mut self.chat_input).hint_text("Message the engineer").desired_width(w));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Send").clicked() || enter) && !self.chat_input.trim().is_empty() {
                send = Some(std::mem::take(&mut self.chat_input));
                r.request_focus();
            }
        });
        send
    }

    fn send_chat(&mut self, text: String, snap: &GameState, view: &EngineerView) {
        if self.chat_rx.is_some() {
            return;
        }
        if let Some(cmd) = engineer::control::parse(&text) {
            self.chat.push(Msg { role: "user".into(), content: text });
            let conf = self.apply_command(cmd);
            if self.cfg.tts_enabled {
                let _ = self.audio.send(AudioCmd::Speak { text: conf.clone(), urgent: false });
            }
            self.chat.push(Msg { role: "assistant".into(), content: conf });
            return;
        }
        self.chat.push(Msg { role: "user".into(), content: text });
        if self.radio_mode && self.cfg.tts_enabled {
            let _ = self.audio.send(AudioCmd::Speak { text: phrases::ack(), urgent: false });
        }
        let system = format!("{}\n\nLive data:\n{}", ai::ENGINEER_PROMPT, engineer::live_context(snap, view));
        let (cfg, history) = (self.cfg.clone(), self.chat.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(ai::complete(&cfg, &system, &history));
        });
        self.chat_rx = Some(rx);
    }

    // ----- shared widgets -----

    fn mode_combo(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        egui::ComboBox::from_id_salt("mode").selected_text(self.cfg.mode.label()).show_ui(ui, |ui| {
            for m in GameMode::ALL {
                changed |= ui.selectable_value(&mut self.cfg.mode, m, m.label()).changed();
            }
        });
        changed
    }

    /// Provider, key, address and model fields. Returns true if anything changed.
    fn provider_form(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let before = self.cfg.provider;
        ui.horizontal(|ui| {
            ui.label("Provider");
            egui::ComboBox::from_id_salt("provider").selected_text(self.cfg.provider.label()).show_ui(ui, |ui| {
                for p in Provider::ALL {
                    ui.selectable_value(&mut self.cfg.provider, p, p.label());
                }
            });
        });
        if self.cfg.provider != before {
            let p = self.cfg.provider;
            self.cfg.use_provider_defaults(p);
            changed = true;
        }
        if self.cfg.provider.needs_key() {
            ui.label("API key");
            changed |= ui.add(egui::TextEdit::singleline(&mut self.cfg.api_key).password(true).desired_width(f32::INFINITY)).changed();
        }
        ui.label("Server address");
        changed |= ui.add(egui::TextEdit::singleline(&mut self.cfg.base_url).desired_width(f32::INFINITY)).changed();
        ui.label("Model");
        changed |= ui.add(egui::TextEdit::singleline(&mut self.cfg.model).desired_width(f32::INFINITY)).changed();
        if self.cfg.provider == Provider::LlamaCpp || self.cfg.provider == Provider::Ollama {
            ui.label(RichText::new("The local server must already be running at this address.").color(MUTED));
        }
        if changed {
            self.dirty = true;
        }
        changed
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        egui::Window::new("Settings").open(&mut open).default_width(420.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut c = false;
                ui.label(RichText::new("Voice and radio").strong());
                c |= ui.checkbox(&mut self.cfg.tts_enabled, "Engineer voice (text to speech)").changed();
                c |= ui.checkbox(&mut self.cfg.radio_ptt, "Radio push to talk").changed();
                ui.separator();
                ui.label(RichText::new("Cue beeps").strong());
                c |= ui.checkbox(&mut self.cfg.beep_brake, "Beep when to brake").changed();
                c |= ui.checkbox(&mut self.cfg.beep_steer, "Beep when to steer").changed();
                c |= ui.checkbox(&mut self.cfg.beep_throttle, "Beep when to get on the throttle").changed();
                c |= ui.add(egui::Slider::new(&mut self.cfg.beep_volume, 0.05..=1.0).text("Beep volume")).changed();
                c |= ui.add(egui::Slider::new(&mut self.cfg.cue_lead_brake, 0.0..=0.8).text("Brake beep lead, seconds")).changed();
                c |= ui.add(egui::Slider::new(&mut self.cfg.cue_lead_steer, 0.0..=0.8).text("Steer beep lead, seconds")).changed();
                c |= ui.add(egui::Slider::new(&mut self.cfg.cue_lead_throttle, 0.0..=0.8).text("Throttle beep lead, seconds")).changed();
                ui.horizontal(|ui| {
                    for (label, kind) in [("Test brake", crate::engineer::cues::CueKind::Brake), ("Test steer", crate::engineer::cues::CueKind::Steer), ("Test throttle", crate::engineer::cues::CueKind::Throttle)] {
                        if ui.button(label).clicked() {
                            let _ = self.audio.send(AudioCmd::Beep(kind, self.cfg.beep_volume));
                        }
                    }
                });
                ui.label(RichText::new("Cues follow your best clean lap on this track (saved between sessions), so drive one clean lap first. Use the lap graphs to check where each beep fires.").color(MUTED));
                ui.separator();
                ui.label(RichText::new("Engineer").strong());
                c |= ui.checkbox(&mut self.cfg.pit_advice, "Pit advising").changed();
                c |= ui.checkbox(&mut self.cfg.chat_enabled, "Chat box").changed();
                ui.horizontal(|ui| {
                    if ui.button("Reset alert changes").clicked() {
                        self.apply_command(engineer::control::Command::ResetAll);
                    }
                    ui.label(RichText::new("In the chat: 'stop fuel alerts', 'alert me more about tyres', 'reset alerts'. Cleared on restart.").color(MUTED));
                });
                c |= ui.checkbox(&mut self.cfg.overlays, "Overlay window (game must be borderless windowed)").changed();
                ui.horizontal(|ui| {
                    ui.label("Session type");
                    c |= self.mode_combo(ui);
                });
                c |= ui.add(egui::Slider::new(&mut self.cfg.wear_limit, 40.0..=90.0).text("Tyre wear limit, percent")).changed();
                c |= ui.add(egui::Slider::new(&mut self.cfg.pit_loss_s, 15.0..=35.0).text("Pit stop time loss, seconds")).changed();
                ui.separator();
                ui.label(RichText::new("AI provider").strong());
                self.provider_form(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("UDP port");
                    c |= ui.add(egui::DragValue::new(&mut self.cfg.udp_port).range(1024..=65535)).changed();
                    ui.label(RichText::new("Restart to apply").color(MUTED));
                });
                if c {
                    self.dirty = true;
                }
            });
        });
        self.show_settings = open;
    }

    fn overlay(&self, ctx: &egui::Context, snap: &GameState, view: &EngineerView) {
        let (snap, view) = (snap.clone(), view.clone());
        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("pitcomms_overlay"),
            egui::ViewportBuilder::default().with_title("Pitcomms overlay").with_inner_size([300.0, 190.0]).with_always_on_top().with_decorations(false),
            move |ctx, _class| {
                if ctx.input(|i| i.pointer.primary_pressed()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                egui::CentralPanel::default().show(ctx, |ui| {
                    let me = snap.me();
                    let l = snap.laps[me];
                    let wear = snap.damage[me].tyre_wear.iter().cloned().fold(0.0, f32::max);
                    ui.label(RichText::new(format!("P{}   Lap {}/{}", l.position, l.lap_num, snap.session.total_laps)).monospace().size(18.0));
                    ui.label(RichText::new(format!("Gap ahead {:.1} s", l.delta_front_ms as f32 / 1000.0)).monospace());
                    ui.label(RichText::new(format!("Tyres {:.0} percent", wear)).monospace().color(wear_color(wear)));
                    ui.label(RichText::new(format!("Fuel {:+.1} laps", snap.status[me].fuel_laps_remaining)).monospace());
                    if let Some(Some(a)) = view.pit.first() {
                        let t = match (a.urgency, a.box_by_lap) {
                            (Urgency::Now, _) => "Box now".to_string(),
                            (_, Some(b)) => format!("Box by lap {b}"),
                            _ => "Tyres last to the end".to_string(),
                        };
                        ui.label(RichText::new(t).strong());
                    }
                    if let Some(last) = view.log.back() {
                        ui.label(RichText::new(last).color(MUTED));
                    }
                });
            },
        );
    }
}

fn status_row(ui: &mut egui::Ui, ok: bool, label: &str, detail: &str) {
    ui.horizontal(|ui| {
        let (txt, col) = if ok { ("OK     ", OK) } else { ("Waiting", WARN) };
        ui.label(RichText::new(txt).color(col).strong().monospace());
        ui.label(RichText::new(label).strong());
        ui.label(RichText::new(detail).color(MUTED));
    });
}

fn bar(ui: &mut egui::Ui, label: &str, value: f32, color: Color32, text: String) {
    ui.label(RichText::new(label).color(MUTED));
    ui.add(egui::ProgressBar::new(value.clamp(0.0, 1.0)).fill(color).text(text).desired_width(ui.available_width()));
}

fn pit_card(ui: &mut egui::Ui, title: &str, a: &PitAdvice) {
    ui.group(|ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        let (txt, col) = match a.urgency {
            Urgency::Now => ("Box now", DANGER),
            Urgency::Soon => ("Box soon", WARN),
            Urgency::None => ("Stay out", OK),
        };
        ui.label(RichText::new(txt).size(24.0).color(col).strong());
        ui.label(&a.headline);
        if let Some(n) = &a.wing_note {
            ui.label(n);
        }
        if let Some(r) = a.rate_per_lap {
            ui.label(RichText::new(format!("Wear rate {:.1} percent per lap. Worst tyre {:.0} percent.", r, a.wear_pct)).color(MUTED));
        }
    });
}

fn telemetry_panel(ui: &mut egui::Ui, s: &GameState, view: &EngineerView) {
    let me = s.me();
    let (t, st, d) = (s.telem[me], s.status[me], s.damage[me]);
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{} km/h", t.speed_kph)).monospace().size(34.0).strong());
    let gear = match t.gear { -1 => "R".to_string(), 0 => "N".to_string(), g => g.to_string() };
    ui.label(RichText::new(format!("Gear {}   {} rpm", gear, t.rpm)).monospace());
    ui.add_space(6.0);
    bar(ui, "Throttle", t.throttle, OK, format!("{:.0}%", t.throttle * 100.0));
    bar(ui, "Brake", t.brake, DANGER, format!("{:.0}%", t.brake * 100.0));
    bar(ui, "Steering", (t.steer + 1.0) / 2.0, ACCENT, format!("{:+.0}%", t.steer * 100.0));
    ui.separator();
    ui.label(RichText::new("Tyres: wear and inner temperature").strong());
    // Per-wheel arrays are ordered rear left, rear right, front left, front right.
    egui::Grid::new("tyres").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
        for (row, cells) in [[("FL", 2usize), ("FR", 3)], [("RL", 0), ("RR", 1)]].iter().enumerate() {
            for (name, i) in cells {
                ui.vertical(|ui| {
                    ui.label(RichText::new(*name).color(MUTED));
                    ui.label(RichText::new(format!("{:.0}%", d.tyre_wear[*i])).monospace().size(20.0).color(wear_color(d.tyre_wear[*i])));
                    ui.label(RichText::new(format!("{} C", t.tyre_inner[*i])).monospace());
                });
            }
            let _ = row;
            ui.end_row();
        }
    });
    ui.separator();
    ui.label(RichText::new("Car").strong());
    ui.label(RichText::new(format!("Fuel {:+.1} laps   Mix {}", st.fuel_laps_remaining, st.fuel_mix)).monospace());
    ui.label(RichText::new(format!("ERS {:.0}%   Brake bias {}", st.ers_store / 40_000.0, st.brake_bias)).monospace());
    ui.label(RichText::new(format!("Wing FL {}  FR {}  R {}", d.fl_wing, d.fr_wing, d.rear_wing)).monospace());
    ui.label(RichText::new(format!("Lockups front {}  rear {}", view.locks.0, view.locks.1)).monospace());
    if s.layout_warning {
        ui.add_space(6.0);
        ui.label(RichText::new("Packet layout differs from F1 25. Some values may be wrong.").color(WARN));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(100));
        let snap = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        let view = self.view.lock().map(|v| v.clone()).unwrap_or_default();
        self.poll_background();
        match self.screen {
            Screen::Connect => self.connect_screen(ctx, &snap),
            Screen::Setup => self.setup_screen(ctx),
            Screen::Main => {
                self.main_screen(ctx, &snap, &view);
                if self.show_settings {
                    self.settings_window(ctx);
                }
                if self.cfg.overlays {
                    self.overlay(ctx, &snap, &view);
                }
            }
        }
        self.sync_settings();
    }
}
