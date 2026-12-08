use std::sync::{Arc, Mutex};
use std::thread;
use std::path::PathBuf;
use eframe::egui;
use serde::{Deserialize, Serialize};
use crimson_engine::{config::CrimsonConfig, execute_game, ansi::strip_ansi};

#[derive(Serialize, Deserialize, Clone)]
struct LauncherConfig {
    game_dir: String,
    console: String,
    profile: String,
    fsr_mode: String,
    framegen: bool,
    afmf_enabled: bool,
    input_mode: String,
    dark_mode: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            game_dir: r"C:\Users\elmar\Downloads\GTA6.Xbox.v1.0.2.1-CYBERLEEK".to_string(),
            console: "Series X".to_string(),
            profile: "balanced".to_string(),
            fsr_mode: "quality".to_string(),
            framegen: true,
            afmf_enabled: true,
            input_mode: "auto".to_string(),
            dark_mode: true,
        }
    }
}

struct CrimsonApp {
    config: LauncherConfig,
    logs: Arc<Mutex<Vec<String>>>,
    status: Arc<Mutex<String>>,
    active_pid: Arc<Mutex<Option<u32>>>,
}

impl CrimsonApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let config = if let Ok(data) = std::fs::read_to_string("crimson-config.json") {
            serde_json::from_str(&data).unwrap_or_default()
        } else {
            LauncherConfig::default()
        };

        Self {
            config,
            logs: Arc::new(Mutex::new(Vec::new())),
            status: Arc::new(Mutex::new("READY".into())),
            active_pid: Arc::new(Mutex::new(None)),
        }
    }

    fn save_config(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.config) {
            let _ = std::fs::write("crimson-config.json", json);
        }
    }

    fn clean_nvidia_dlls(&self) {
        let game_path = PathBuf::from(&self.config.game_dir);
        if !game_path.exists() { return; }
        let remnants = ["nvngx.dll", "_nvngx.dll", "sl.common.dll", "sl.interposer.dll", "sl.dlss.dll", "sl.nis.dll", "sl.reflex.dll"];
        for f in remnants {
            let p = game_path.join(f);
            if p.exists() {
                let _ = std::fs::remove_file(&p);
                let mut l = self.logs.lock().unwrap();
                l.push(format!("[CLEANUP] NVIDIA remnant removed: {}", f));
            }
        }
    }

    fn run_game(&self) {
        let config = self.config.clone();
        let logs = self.logs.clone();
        let status = self.status.clone();
        let active_pid = self.active_pid.clone();

        self.clean_nvidia_dlls();
        self.save_config();

        thread::spawn(move || {
            let game_dir = PathBuf::from(&config.game_dir);
            let game_exe_path = game_dir.join("game_scarlett_master.exe");

            *status.lock().unwrap() = "PLAYING...".into();

            if !game_dir.exists() {
                logs.lock().unwrap().push(format!("[ERROR] Game folder not found: {}", game_dir.display()));
                *status.lock().unwrap() = "ERROR".into();
                return;
            }

            if !game_exe_path.exists() {
                logs.lock().unwrap().push(format!("[ERROR] game_scarlett_master.exe not found in: {}", game_exe_path.display()));
                *status.lock().unwrap() = "ERROR".into();
                return;
            }

            let mut crimson_config = CrimsonConfig::default();
            crimson_config.game_path = game_exe_path;

            crimson_config.console = if config.console.contains("Series S") { "series-s".to_string() } else { "series-x".to_string() };
            crimson_config.profile = config.profile.clone();
            crimson_config.fsr_mode = config.fsr_mode.clone();
            crimson_config.framegen = config.framegen;
            crimson_config.input_mode = match config.input_mode.as_str() {
                "keyboardmouse" => crimson_engine::config::InputMode::KeyboardMouse,
                "controller" => crimson_engine::config::InputMode::Controller,
                _ => crimson_engine::config::InputMode::Auto,
            };

            if crimson_config.console == "series-x" {
                crimson_config.vram_budget_mb = 16384;
                crimson_config.texture_ram_mb = 4096;
            } else {
                crimson_config.vram_budget_mb = 8192;
                crimson_config.texture_ram_mb = 4096;
            }

            crimson_config.apply_env_vars();

            logs.lock().unwrap().push(format!(
                "[CRIMSON EXEC] game_scarlett_master.exe | Console: {} | Profile: {} | FSR: {} | FrameGen: {} | Input: {} | VRAM: {}MB | AFMF: {}",
                crimson_config.console, crimson_config.profile, crimson_config.fsr_mode, crimson_config.framegen, crimson_config.input_mode.display_name(), crimson_config.vram_budget_mb, config.afmf_enabled
            ));

            match execute_game(&crimson_config.game_path, &crimson_config, Some(&logs)) {
                Ok(exit_code) => {
                    logs.lock().unwrap().push(format!("[OK] Game exited with code: {}", exit_code));
                    *status.lock().unwrap() = "READY".into();
                    *active_pid.lock().unwrap() = None;
                }
                Err(e) => {
                    let err_msg = format!("{}", e);
                    let err_chain = format!("{:?}", e);
                    logs.lock().unwrap().push(format!("[ERROR] Crimson engine failed: {}", err_msg));
                    logs.lock().unwrap().push(format!("[ERROR] Details: {}", err_chain));
                    *status.lock().unwrap() = format!("ERROR: {}", err_msg);
                    *active_pid.lock().unwrap() = None;
                }
            }
        });
    }
}

impl eframe::App for CrimsonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut visuals = if self.config.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = if self.config.dark_mode {
            egui::Color32::from_rgb(18, 18, 24)
        } else {
            egui::Color32::from_rgb(248, 249, 252)
        };
        visuals.window_rounding = egui::Rounding::same(8.0);
        visuals.widgets.noninteractive.bg_fill = if self.config.dark_mode {
            egui::Color32::from_rgb(28, 28, 36)
        } else {
            egui::Color32::from_rgb(255, 255, 255)
        };
        visuals.extreme_bg_color = if self.config.dark_mode {
            egui::Color32::from_rgb(12, 12, 18)
        } else {
            egui::Color32::from_rgb(255, 255, 255)
        };
        ctx.set_visuals(visuals);

        let accent_color = egui::Color32::from_rgb(230, 60, 30);
        let text_color = if self.config.dark_mode { egui::Color32::from_gray(220) } else { egui::Color32::from_gray(30) };
        let muted_color = if self.config.dark_mode { egui::Color32::from_gray(140) } else { egui::Color32::from_gray(100) };

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(12.0);

            // Header
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("CRIMSON LAUNCHER").strong().color(accent_color).size(22.0));
                ui.label(egui::RichText::new("GTA 6 Xbox (AMD RDNA)").size(14.0).color(muted_color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.config.dark_mode { "☀ Light" } else { "🌙 Dark" }).clicked() {
                        self.config.dark_mode = !self.config.dark_mode;
                        self.save_config();
                    }
                    ui.add_space(8.0);
                    let s = self.status.lock().unwrap().clone();
                    let badge_color = match s.as_str() {
                        "PLAYING..." => egui::Color32::from_rgb(255, 140, 0),
                        "ERROR" => egui::Color32::from_rgb(220, 20, 60),
                        _ => egui::Color32::from_rgb(0, 204, 102),
                    };
                    ui.label(egui::RichText::new(format!("● {}", s)).strong().color(badge_color).size(13.0));
                });
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(12.0);

            // GPU Badge
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("GPU: AMD Radeon RX (RDNA 3/4)  •  100% AMD  •  FSR 4  •  AFMF  •  UMA")
                    .strong().color(egui::Color32::from_rgb(220, 70, 30)).size(12.0));
            });
            ui.add_space(16.0);

            // Game Path
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Game Folder:").strong().color(text_color).size(13.0));
                    ui.add_space(8.0);
                    let path_text = if self.config.game_dir.len() > 60 {
                        format!("...{}", &self.config.game_dir[self.config.game_dir.len()-57..])
                    } else {
                        self.config.game_dir.clone()
                    };
                    ui.label(egui::RichText::new(path_text).monospace().size(11.0).color(muted_color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Browse").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.config.game_dir = dir.display().to_string();
                                self.save_config();
                            }
                        }
                    });
                });
            });
            ui.add_space(10.0);

            // Main Settings Grid
            egui::Grid::new("settings_grid").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
                // Console
                ui.label(egui::RichText::new("Console:").strong().color(text_color));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.config.console, "Series S".to_string(), "Series S (8GB, +20 FPS)");
                    ui.add_space(12.0);
                    ui.radio_value(&mut self.config.console, "Series X".to_string(), "Series X (16GB, 4K)");
                });
                ui.end_row();

                // Profile
                ui.label(egui::RichText::new("Profile FPS:").strong().color(text_color));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.config.profile, "fast".to_string(), "Bajo (+20 FPS)");
                    ui.add_space(12.0);
                    ui.radio_value(&mut self.config.profile, "balanced".to_string(), "Medio");
                    ui.add_space(12.0);
                    ui.radio_value(&mut self.config.profile, "quality".to_string(), "Calidad");
                });
                ui.end_row();

                // FSR
                ui.label(egui::RichText::new("FSR 4 (AMD):").strong().color(text_color));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.config.fsr_mode, "off".to_string(), "Off");
                    ui.add_space(8.0);
                    ui.radio_value(&mut self.config.fsr_mode, "performance".to_string(), "Performance");
                    ui.add_space(8.0);
                    ui.radio_value(&mut self.config.fsr_mode, "balanced".to_string(), "Balanced");
                    ui.add_space(8.0);
                    ui.radio_value(&mut self.config.fsr_mode, "quality".to_string(), "Quality");
                });
                ui.end_row();

                // Frame Gen
                ui.label(egui::RichText::new("Frame Generation:").strong().color(text_color));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.config.framegen, "FSR 3 Frame Gen");
                    ui.add_space(16.0);
                    ui.checkbox(&mut self.config.afmf_enabled, "AFMF Driver Frame Gen");
                });
                ui.end_row();

                // Input Mode
                ui.label(egui::RichText::new("Input Mode:").strong().color(text_color));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.config.input_mode, "auto".to_string(), "Auto (Detect)");
                    ui.add_space(8.0);
                    ui.radio_value(&mut self.config.input_mode, "keyboardmouse".to_string(), "Keyboard + Mouse");
                    ui.add_space(8.0);
                    ui.radio_value(&mut self.config.input_mode, "controller".to_string(), "Controller / Gamepad");
                });
                ui.end_row();
            });

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(12.0);

            // Action Buttons
            ui.horizontal_centered(|ui| {
                let btn_large = |ui: &mut egui::Ui, text: &str, color: egui::Color32, fill: egui::Color32| {
                    ui.add(egui::Button::new(egui::RichText::new(text).strong().size(14.0).color(color))
                        .fill(fill)
                        .min_size(egui::vec2(180.0, 44.0))
                        .rounding(egui::Rounding::same(6.0)))
                };

                // PLAY
                if btn_large(ui, "▶ JUGAR", egui::Color32::WHITE, accent_color).clicked() {
                    self.run_game();
                }
                ui.add_space(12.0);

                // PAUSE
                let pause_fill = if self.config.dark_mode { egui::Color32::from_rgb(80, 40, 30) } else { egui::Color32::from_rgb(255, 220, 200) };
                let pause_color = if self.config.dark_mode { egui::Color32::from_rgb(255, 180, 100) } else { egui::Color32::from_rgb(180, 100, 30) };
                if btn_large(ui, "⏸ PAUSAR", pause_color, pause_fill).clicked() {
                    let mut l = self.logs.lock().unwrap();
                    l.push("[CONTROL] Pause requested - use F1 in-game overlay to resume.".into());
                }
                ui.add_space(12.0);

                // SAVE CONFIG
                let save_fill = if self.config.dark_mode { egui::Color32::from_rgb(30, 60, 40) } else { egui::Color32::from_rgb(200, 240, 220) };
                let save_color = if self.config.dark_mode { egui::Color32::from_rgb(100, 220, 140) } else { egui::Color32::from_rgb(30, 140, 80) };
                if btn_large(ui, "💾 GUARDAR", save_color, save_fill).clicked() {
                    self.save_config();
                    let mut l = self.logs.lock().unwrap();
                    l.push("[OK] Configuration saved to crimson-config.json".into());
                }
            });

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(10.0);

            // Console / Logs - fills remaining space with visible frame
            let available_rect = ui.available_rect_before_wrap();
            let log_rect = egui::Rect::from_min_size(
                available_rect.min,
                egui::vec2(available_rect.width(), available_rect.height().max(200.0))
            );

            // Draw background frame for log panel
            let log_bg_color = if self.config.dark_mode {
                egui::Color32::from_rgb(12, 12, 18)
            } else {
                egui::Color32::from_rgb(240, 240, 245)
            };
            ui.painter().rect_filled(log_rect, egui::Rounding::same(6.0), log_bg_color);
            ui.painter().rect_stroke(log_rect, egui::Rounding::same(6.0), egui::Stroke::new(1.0_f32, if self.config.dark_mode { egui::Color32::from_rgb(60, 60, 70) } else { egui::Color32::from_rgb(200, 200, 210) }));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(log_rect.shrink(8.0)), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("CONSOLE & LIVE LOGS").strong().color(text_color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Clear").clicked() {
                            self.logs.lock().unwrap().clear();
                        }
                    });
                });
                ui.add_space(4.0);

                let logs = self.logs.clone();
                let inner_rect = ui.available_rect_before_wrap();
                egui::ScrollArea::vertical()
                    .max_height(inner_rect.height())
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let l = logs.lock().unwrap();
                        for line in l.iter() {
                            let clean_line = strip_ansi(line);
                            ui.label(egui::RichText::new(clean_line).monospace().size(11.0).color(if self.config.dark_mode { egui::Color32::from_gray(180) } else { egui::Color32::from_gray(50) }));
                        }
                        if l.is_empty() {
                            ui.label(egui::RichText::new("[READY] Select game folder and press JUGAR to start GTA 6 with Crimson engine...")
                                .monospace().size(11.0).color(muted_color));
                        }
                    });
            });

            ui.add_space(8.0);
            ui.horizontal_centered(|ui| {
                ui.label(egui::RichText::new("F1 inside game opens in-game overlay with 9 tabs (PICTURE, LIGHTING, MEMORY, FRAME GEN, DISPLAY, STATS, CONTROLS, TOOLS, ADVANCED)")
                    .size(10.0).color(muted_color));
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([580.0, 720.0])
            .with_min_inner_size([580.0, 650.0])
            .with_max_inner_size([580.0, f32::INFINITY])
            .with_title("Crimson Launcher - GTA 6 Xbox (AMD RDNA Edition)"),
        ..Default::default()
    };
    eframe::run_native("Crimson Launcher", options, Box::new(|cc| Ok(Box::new(CrimsonApp::new(cc)))))
}