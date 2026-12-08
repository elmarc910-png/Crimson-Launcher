//! Crimson Engine - Native PE64/DLL execution entry point
//! Standalone 100% Rust engine, zero external dependencies

use anyhow::Result;
use std::path::PathBuf;
use crimson_engine::{config::CrimsonConfig, execute_game};

fn main() -> Result<()> {
    // Initialize logging
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Load config from file or use defaults
    let config_path = PathBuf::from("crimson-config.json");
    let config = if config_path.exists() {
        CrimsonConfig::load(&config_path)?
    } else {
        CrimsonConfig::default()
    };

    // Verify game path exists
    if !config.game_path.exists() {
        eprintln!("Game executable not found: {}", config.game_path.display());
        eprintln!("Set game_path in crimson-config.json or pass as argument");
        std::process::exit(1);
    }

    tracing::info!("Starting Crimson Engine");
    tracing::info!("Game: {}", config.game_path.display());
    tracing::info!("Console: {}", config.console);
    tracing::info!("Profile: {}", config.profile);
    tracing::info!("FSR: {}", config.fsr_mode);
    tracing::info!("FrameGen: {}", config.framegen);
    tracing::info!("VRAM Budget: {} MB", config.vram_budget_mb);

    // Execute the game
    let logs: Option<std::sync::Arc<std::sync::Mutex<Vec<String>>>> = None;
    let exit_code = execute_game(&config.game_path, &config, logs.as_ref())?;

    tracing::info!("Game exited with code: {}", exit_code);
    Ok(())
}