//! Configuration application - maps launcher config to environment variables
//! for the native Crimson engine

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Input mode for in-game overlay
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InputMode {
    /// Auto-detect based on connected devices
    Auto,
    /// Keyboard and mouse
    KeyboardMouse,
    /// Gamepad / Controller
    Controller,
}

impl Default for InputMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl InputMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            InputMode::Auto => "auto",
            InputMode::KeyboardMouse => "keyboardmouse",
            InputMode::Controller => "controller",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            InputMode::Auto => "Auto (Detect)",
            InputMode::KeyboardMouse => "Keyboard + Mouse",
            InputMode::Controller => "Controller / Gamepad",
        }
    }
}

/// Crimson engine configuration (matches launcher config)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrimsonConfig {
    /// Game executable path
    pub game_path: PathBuf,
    /// Console type: "series-s" or "series-x"
    pub console: String,
    /// Performance profile: "fast", "balanced", "quality"
    pub profile: String,
    /// FSR mode: "off", "performance", "quality"
    pub fsr_mode: String,
    /// Frame generation enabled
    pub framegen: bool,
    /// Input mode for overlay
    pub input_mode: InputMode,
    /// VRAM budget in MB
    pub vram_budget_mb: u32,
    /// Texture RAM budget in MB
    pub texture_ram_mb: u32,
    /// UMA (Unified Memory Architecture) enabled
    pub uma: bool,
    /// VICTORY_THIN (minimal logging)
    pub thin: bool,
    /// VICTORY_OWN_UPSCALER
    pub own_upscaler: bool,
    /// VICTORY_COMPOSE
    pub compose: bool,
    /// VICTORY_UPLOAD_AHEAD
    pub upload_ahead: bool,
    /// VICTORY_MAP_THREADS
    pub map_threads: u32,
    /// VICTORY_TEXTURE_STAGE_MS
    pub texture_stage_ms: u32,
    /// VICTORY_TEXTURE_CATCHUP
    pub texture_catchup: bool,
    /// VICTORY_TEXTURE_NO_WAIT
    pub texture_no_wait: bool,
    /// VICTORY_TEXTURE_DROP_MIPS
    pub texture_drop_mips: bool,
    /// VICTORY_BVH_BUILDER
    pub bvh_builder: String,
    /// VICTORY_COLOR_CLAMP
    pub color_clamp: bool,
    /// VICTORY_PROBE_RAYS
    pub probe_rays: u32,
    /// VICTORY_SYNC_AT_SUBMIT
    pub sync_at_submit: bool,
    /// VICTORY_INPLACE
    pub inplace: bool,
    /// VICTORY_UMA_DMA
    pub uma_dma: bool,
    /// VICTORY_UMA_NO_WAIT
    pub uma_no_wait: bool,
    /// VICTORY_FFX (FidelityFX path)
    pub ffx_path: Option<PathBuf>,
    /// VICTORY_FFX_FG_DIR (Frame Gen path)
    pub ffx_fg_dir: Option<PathBuf>,
    /// VICTORY_FIDELITYFX_DIR
    pub fidelityfx_dir: Option<PathBuf>,
    /// VICTORY_CARD_ROOM_FOR_TARGETS_MB
    pub card_room_mb: u32,
}

impl Default for CrimsonConfig {
    fn default() -> Self {
        Self {
            game_path: PathBuf::from(""),
            console: "series-x".to_string(),
            profile: "balanced".to_string(),
            fsr_mode: "quality".to_string(),
            framegen: true,
            input_mode: InputMode::Auto,
            vram_budget_mb: 16384,
            texture_ram_mb: 4096,
            uma: true,
            thin: false,
            own_upscaler: true,
            compose: true,
            upload_ahead: true,
            map_threads: 8,
            texture_stage_ms: 16,
            texture_catchup: true,
            texture_no_wait: false,
            texture_drop_mips: true,
            bvh_builder: "fast".to_string(),
            color_clamp: true,
            probe_rays: 4,
            sync_at_submit: true,
            inplace: true,
            uma_dma: true,
            uma_no_wait: true,
            ffx_path: None,
            ffx_fg_dir: None,
            fidelityfx_dir: None,
            card_room_mb: 512,
        }
    }
}

impl CrimsonConfig {
    /// Apply configuration as environment variables
    pub fn apply_env_vars(&self) {
        // Console selection
        match self.console.as_str() {
            "series-s" => {
                std::env::set_var("VICTORY_CONSOLE", "series-s");
                std::env::set_var("VICTORY_UMA", "1");
                std::env::set_var("VICTORY_INPLACE", "1");
            }
            "series-x" => {
                std::env::set_var("VICTORY_CONSOLE", "series-x");
                std::env::set_var("VICTORY_UMA", "1");
                std::env::set_var("VICTORY_INPLACE", "1");
            }
            _ => {}
        }

        // Profile settings
        match self.profile.as_str() {
            "fast" => {
                // +20 FPS target - aggressive settings
                std::env::set_var("VICTORY_FSR_4K", "performance");
                std::env::set_var("VICTORY_FRAMEGEN", "1");
                std::env::set_var("VICTORY_THIN", "1");
                std::env::set_var("VICTORY_UPLOAD_AHEAD", "1");
                std::env::set_var("VICTORY_MAP_THREADS", "16");
                std::env::set_var("VICTORY_TEXTURE_STAGE_MS", "8");
                std::env::set_var("VICTORY_TEXTURE_CATCHUP", "1");
                std::env::set_var("VICTORY_TEXTURE_NO_WAIT", "1");
                std::env::set_var("VICTORY_TEXTURE_DROP_MIPS", "1");
                std::env::set_var("VICTORY_BVH_BUILDER", "fast");
                std::env::set_var("VICTORY_COLOR_CLAMP", "1");
                std::env::set_var("VICTORY_PROBE_RAYS", "2");
                std::env::set_var("VICTORY_SYNC_AT_SUBMIT", "1");
                std::env::set_var("VICTORY_UMA_DMA", "1");
                std::env::set_var("VICTORY_UMA_NO_WAIT", "1");
            }
            "balanced" => {
                std::env::set_var("VICTORY_FSR_4K", "balanced");
                std::env::set_var("VICTORY_FRAMEGEN", if self.framegen { "1" } else { "0" });
                std::env::set_var("VICTORY_UPLOAD_AHEAD", "1");
                std::env::set_var("VICTORY_MAP_THREADS", "8");
                std::env::set_var("VICTORY_TEXTURE_STAGE_MS", "16");
                std::env::set_var("VICTORY_TEXTURE_CATCHUP", "1");
                std::env::set_var("VICTORY_TEXTURE_NO_WAIT", "0");
                std::env::set_var("VICTORY_TEXTURE_DROP_MIPS", "1");
                std::env::set_var("VICTORY_BVH_BUILDER", "balanced");
                std::env::set_var("VICTORY_COLOR_CLAMP", "1");
                std::env::set_var("VICTORY_PROBE_RAYS", "4");
                std::env::set_var("VICTORY_SYNC_AT_SUBMIT", "1");
                std::env::set_var("VICTORY_UMA_DMA", "1");
                std::env::set_var("VICTORY_UMA_NO_WAIT", "1");
            }
            "quality" => {
                std::env::set_var("VICTORY_FSR_4K", "quality");
                std::env::set_var("VICTORY_FRAMEGEN", if self.framegen { "1" } else { "0" });
                std::env::set_var("VICTORY_UPLOAD_AHEAD", "1");
                std::env::set_var("VICTORY_MAP_THREADS", "4");
                std::env::set_var("VICTORY_TEXTURE_STAGE_MS", "32");
                std::env::set_var("VICTORY_TEXTURE_CATCHUP", "1");
                std::env::set_var("VICTORY_TEXTURE_NO_WAIT", "0");
                std::env::set_var("VICTORY_TEXTURE_DROP_MIPS", "0");
                std::env::set_var("VICTORY_BVH_BUILDER", "quality");
                std::env::set_var("VICTORY_COLOR_CLAMP", "1");
                std::env::set_var("VICTORY_PROBE_RAYS", "8");
                std::env::set_var("VICTORY_SYNC_AT_SUBMIT", "1");
                std::env::set_var("VICTORY_UMA_DMA", "1");
                std::env::set_var("VICTORY_UMA_NO_WAIT", "0");
            }
            _ => {}
        }

        // Override FSR mode if explicitly set
        match self.fsr_mode.as_str() {
            "off" => std::env::remove_var("VICTORY_FSR_4K"),
            "performance" => std::env::set_var("VICTORY_FSR_4K", "performance"),
            "balanced" => std::env::set_var("VICTORY_FSR_4K", "balanced"),
            "quality" => std::env::set_var("VICTORY_FSR_4K", "quality"),
            _ => {}
        }

        // FrameGen override
        std::env::set_var("VICTORY_FRAMEGEN", if self.framegen { "1" } else { "0" });

        // VRAM budget
        std::env::set_var("VICTORY_CARD_ROOM_FOR_TARGETS_MB", self.card_room_mb.to_string());
        std::env::set_var("VICTORY_TEXTURE_RAM", self.texture_ram_mb.to_string());

        // Thin/own upscaler/compose
        std::env::set_var("VICTORY_THIN", if self.thin { "1" } else { "0" });
        std::env::set_var("VICTORY_OWN_UPSCALER", if self.own_upscaler { "1" } else { "0" });
        std::env::set_var("VICTORY_COMPOSE", if self.compose { "1" } else { "0" });
        std::env::set_var("VICTORY_UPLOAD_AHEAD", if self.upload_ahead { "1" } else { "0" });

        // Threading
        std::env::set_var("VICTORY_MAP_THREADS", self.map_threads.to_string());

        // Texture streaming
        std::env::set_var("VICTORY_TEXTURE_STAGE_MS", self.texture_stage_ms.to_string());
        std::env::set_var("VICTORY_TEXTURE_CATCHUP", if self.texture_catchup { "1" } else { "0" });
        std::env::set_var("VICTORY_TEXTURE_NO_WAIT", if self.texture_no_wait { "1" } else { "0" });
        std::env::set_var("VICTORY_TEXTURE_DROP_MIPS", if self.texture_drop_mips { "1" } else { "0" });

        // Pipeline
        std::env::set_var("VICTORY_BVH_BUILDER", &self.bvh_builder);
        std::env::set_var("VICTORY_COLOR_CLAMP", if self.color_clamp { "1" } else { "0" });
        std::env::set_var("VICTORY_PROBE_RAYS", self.probe_rays.to_string());
        std::env::set_var("VICTORY_SYNC_AT_SUBMIT", if self.sync_at_submit { "1" } else { "0" });

        // UMA
        std::env::set_var("VICTORY_UMA", if self.uma { "1" } else { "0" });
        std::env::set_var("VICTORY_INPLACE", if self.inplace { "1" } else { "0" });
        std::env::set_var("VICTORY_UMA_DMA", if self.uma_dma { "1" } else { "0" });
        std::env::set_var("VICTORY_UMA_NO_WAIT", if self.uma_no_wait { "1" } else { "0" });

        // FidelityFX paths
        if let Some(path) = &self.ffx_path {
            std::env::set_var("VICTORY_FFX", path.to_string_lossy().to_string());
            std::env::set_var("VICTORY_FIDELITYFX_DIR", path.to_string_lossy().to_string());
        }
        if let Some(path) = &self.ffx_fg_dir {
            std::env::set_var("VICTORY_FFX_FG_DIR", path.to_string_lossy().to_string());
        }
        if let Some(path) = &self.fidelityfx_dir {
            std::env::set_var("VICTORY_FIDELITYFX_DIR", path.to_string_lossy().to_string());
        }

        // Also set CRIMSON_* vars for native engine
        std::env::set_var("CRIMSON_CONSOLE", &self.console);
        std::env::set_var("CRIMSON_PROFILE", &self.profile);
        std::env::set_var("CRIMSON_FSR_MODE", &self.fsr_mode);
        std::env::set_var("CRIMSON_FRAMEGEN", if self.framegen { "1" } else { "0" });
        std::env::set_var("CRIMSON_INPUT_MODE", self.input_mode.as_str());
        std::env::set_var("CRIMSON_VRAM_BUDGET_MB", self.vram_budget_mb.to_string());
        std::env::set_var("CRIMSON_TEXTURE_RAM_MB", self.texture_ram_mb.to_string());
    }

    /// Load from JSON file
    pub fn load(path: &PathBuf) -> Result<Self> {
        let data = std::fs::read_to_string(path)?;
        let config: CrimsonConfig = serde_json::from_str(&data)?;
        Ok(config)
    }

    /// Save to JSON file
    pub fn save(&self, path: &PathBuf) -> Result<()> {
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(path, data)?;
        Ok(())
    }
}