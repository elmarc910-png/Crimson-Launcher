//! In-game overlay menu (F1) - Save and Restart / Save on Next Restart
//! Supports input mode adaptation: Auto / Keyboard+Mouse / Controller

use anyhow::Result;
use parking_lot::Mutex;
use std::sync::Arc;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Direct3D12::*;
use windows_sys::Win32::Graphics::Dxgi::*;

/// Input mode for overlay control adaptation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Auto,
    KeyboardMouse,
    Controller,
}

impl Default for InputMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl InputMode {
    pub fn from_env() -> Self {
        std::env::var("CRIMSON_INPUT_MODE")
            .map(|v| match v.as_str() {
                "keyboardmouse" => InputMode::KeyboardMouse,
                "controller" => InputMode::Controller,
                _ => InputMode::Auto,
            })
            .unwrap_or(InputMode::Auto)
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            InputMode::Auto => "Auto (Detect)",
            InputMode::KeyboardMouse => "Keyboard + Mouse",
            InputMode::Controller => "Controller / Gamepad",
        }
    }

    /// Returns true if current mode should use keyboard/mouse controls
    pub fn use_keyboard_mouse(&self) -> bool {
        match self {
            InputMode::KeyboardMouse => true,
            InputMode::Controller => false,
            InputMode::Auto => {
                // Auto-detect: check if controller is connected
                // For now, default to keyboard+mouse if no explicit controller
                // In a real implementation, this would use XInput to check for connected controllers
                true
            }
        }
    }
}

/// Simple controller state (for XInput integration)
#[derive(Default, Clone, Copy)]
struct ControllerState {
    connected: bool,
    dpad_up: bool,
    dpad_down: bool,
    dpad_left: bool,
    dpad_right: bool,
    a_button: bool,
    b_button: bool,
    start_button: bool,
    back_button: bool,
}

// Simple immediate-mode style menu state
static MENU_STATE: Mutex<MenuState> = Mutex::new(MenuState::default());

#[derive(Default)]
struct MenuState {
    open: bool,
    selected: usize,
    items: Vec<MenuItem>,
    config: MenuConfig,
    input_mode: InputMode,
    controller_state: ControllerState,
}

#[derive(Clone, Copy)]
enum MenuItem {
    SaveAndRestart,
    SaveOnNextRestart,
    Resume,
    Quit,
}

#[derive(Default)]
struct MenuConfig {
    console: u8,      // 0=Series S, 1=Series X
    profile: u8,      // 0=Bajo, 1=Medio, 2=Alto, 3=Ultra
    fsr_mode: u8,     // 0=Off, 1=Performance, 2=Balanced, 3=Quality
    framegen: bool,
    vram_budget: u32,
}

impl MenuState {
    fn new() -> Self {
        Self {
            open: false,
            selected: 0,
            items: vec![
                MenuItem::SaveAndRestart,
                MenuItem::SaveOnNextRestart,
                MenuItem::Resume,
                MenuItem::Quit,
            ],
            config: MenuConfig::default(),
            input_mode: InputMode::from_env(),
            controller_state: ControllerState::default(),
        }
    }

    fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.selected = 0;
            tracing::info!("Overlay menu OPENED (Input Mode: {})", self.input_mode.display_name());
        } else {
            tracing::info!("Overlay menu CLOSED");
        }
    }

    fn is_open(&self) -> bool {
        self.open
    }

    fn handle_key(&mut self, vkey: u32) {
        // Keyboard/mouse input handling
        if self.input_mode.use_keyboard_mouse() {
            match vkey {
                0x26 => { // VK_UP
                    if self.selected > 0 {
                        self.selected -= 1;
                    }
                }
                0x28 => { // VK_DOWN
                    if self.selected + 1 < self.items.len() {
                        self.selected += 1;
                    }
                }
                0x0D => { // VK_RETURN
                    self.execute_selected();
                }
                0x1B => { // VK_ESCAPE
                    self.open = false;
                }
                _ => {}
            }
        }
        // Controller input handling would go here when XInput is integrated
    }

    /// Handle controller input (for XInput integration)
    fn handle_controller(&mut self, connected: bool, dpad_up: bool, dpad_down: bool, a_button: bool, b_button: bool, start_button: bool, back_button: bool) {
        self.controller_state.connected = connected;

        if !self.input_mode.use_keyboard_mouse() || (self.input_mode == InputMode::Auto && connected) {
            if dpad_up && !self.controller_state.dpad_up {
                if self.selected > 0 { self.selected -= 1; }
            }
            if dpad_down && !self.controller_state.dpad_down {
                if self.selected + 1 < self.items.len() { self.selected += 1; }
            }
            if a_button && !self.controller_state.a_button {
                self.execute_selected();
            }
            if b_button && !self.controller_state.b_button {
                self.open = false;
            }
            if start_button && !self.controller_state.start_button {
                self.open = !self.open;
            }

            self.controller_state.dpad_up = dpad_up;
            self.controller_state.dpad_down = dpad_down;
            self.controller_state.a_button = a_button;
            self.controller_state.b_button = b_button;
            self.controller_state.start_button = start_button;
            self.controller_state.back_button = back_button;
        }
    }

    fn execute_selected(&mut self) {
        match self.items[self.selected] {
            MenuItem::SaveAndRestart => {
                self.save_config();
                self.request_restart();
            }
            MenuItem::SaveOnNextRestart => {
                self.save_config();
                self.open = false;
            }
            MenuItem::Resume => {
                self.open = false;
            }
            MenuItem::Quit => {
                std::process::exit(0);
            }
        }
    }

    fn save_config(&self) {
        use std::fs;
        let config_json = serde_json::json!({
            "console": self.config.console,
            "profile": self.config.profile,
            "fsr_mode": self.config.fsr_mode,
            "framegen": self.config.framegen,
            "vram_budget": self.config.vram_budget,
        });

        let path = dirs::data_local_dir()
            .unwrap_or_else(|| std::env::current_dir().unwrap())
            .join("Crimson")
            .join("crimson-config.json");

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).ok();
        }

        fs::write(&path, serde_json::to_string_pretty(&config_json).unwrap()).ok();
        tracing::info!("Config saved to: {}", path.display());
    }

    fn request_restart(&self) {
        // Signal the game to restart - in practice this would communicate with the launcher
        tracing::info!("Restart requested - game should exit and launcher will restart");
        std::process::exit(42); // Special exit code for restart
    }
}

pub struct OverlayMenu {
    // Rendering resources would go here (ImGui, custom renderer, etc.)
}

impl OverlayMenu {
    pub fn new() -> Result<Self> {
        Ok(Self {})
    }

    pub fn toggle(&mut self) {
        MENU_STATE.lock().toggle();
    }

    pub fn is_open(&self) -> bool {
        MENU_STATE.lock().is_open()
    }

    pub fn handle_key(&mut self, vkey: u32) {
        MENU_STATE.lock().handle_key(vkey);
    }

    pub fn render(&mut self, swapchain: *mut std::ffi::c_void) {
        let mut state = MENU_STATE.lock();
        if !state.open {
            return;
        }

        // Render menu using D3D12 immediate mode or ImGui
        // This is a placeholder - real implementation would use imgui or custom D3D12 rendering
        self.draw_menu_d3d12(swapchain, &state);
    }

    fn draw_menu_d3d12(&self, swapchain: *mut std::ffi::c_void, state: &MenuState) {
        // TODO: Implement actual D3D12 rendering
        // For now, we'll use a simple approach - the menu logic works,
        // rendering would require setting up ImGui or a custom quad renderer
        tracing::debug!("Menu render called, open={}, selected={}", state.open, state.selected);
    }

    // Static methods for input hook
    pub fn toggle_static() {
        MENU_STATE.lock().toggle();
    }

    pub fn is_open_static() -> bool {
        MENU_STATE.lock().is_open()
    }

    pub fn handle_key_static(vkey: u32) {
        MENU_STATE.lock().handle_key(vkey);
    }
}