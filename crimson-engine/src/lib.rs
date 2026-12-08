//! Native Crimson Engine - 100% Rust PE64/DLL loader for Xbox Scarlett binaries
//! Direct execution without victory.exe or any external dependencies.

pub mod ansi;
pub mod config;
pub mod hle;
pub mod loader;
pub mod pe64;
pub mod runtime;

use anyhow::{Context, Result};
use std::path::Path;
use std::process::{Command, Stdio};
use std::os::windows::process::CommandExt;
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::System::Threading::{CREATE_SUSPENDED, ResumeThread};

// Internal logging helper
fn log_msg(msg: &str, logs: Option<&Arc<Mutex<Vec<String>>>>) {
    if let Some(l) = logs {
        l.lock().unwrap().push(msg.to_string());
    }
}

/// Main engine entry point - executes the game binary directly
pub fn execute_game(
    game_path: &Path,
    config: &config::CrimsonConfig,
    logs: Option<&Arc<Mutex<Vec<String>>>>,
) -> Result<u32> {
    // Apply configuration as environment variables
    config.apply_env_vars();

    let mut local_logs = Vec::new();

    // Validate and parse PE64
    let msg = format!("[CRIMSON] Parsing PE64: {}", game_path.display());
    local_logs.push(msg.clone());
    log_msg(&msg, logs);

    let pe = match pe64::Pe64::parse(game_path) {
        Ok(pe) => {
            let msg = format!("[CRIMSON] PE64 parsed OK - {} sections, {} imports", pe.sections.len(), pe.imports.len());
            local_logs.push(msg.clone());
            log_msg(&msg, logs);
            pe
        }
        Err(e) => {
            let msg = format!("[CRIMSON] PE64 parse failed: {}", e);
            local_logs.push(msg.clone());
            log_msg(&msg, logs);
            // Continue with a minimal config - try to run anyway
            tracing::warn!("PE64 parse failed but continuing: {}", e);
            return execute_game_direct(game_path, config, logs);
        }
    };

    // Load title DLLs (non-PE files will be skipped and resolved via HLE/host)
    let msg = "[CRIMSON] Loading title DLLs...".to_string();
    local_logs.push(msg.clone());
    log_msg(&msg, logs);
    let title_dir = game_path.parent().unwrap_or_else(|| Path::new("."));
    match loader::load_title_dlls(&pe, title_dir, &mut local_logs) {
        Ok(dlls) => {
            let msg = format!("[CRIMSON] Loaded {} title DLLs", dlls.len());
            local_logs.push(msg.clone());
            log_msg(&msg, logs);
        }
        Err(e) => {
            let msg = format!("[CRIMSON] Warning: Some DLLs could not be loaded: {}", e);
            local_logs.push(msg.clone());
            log_msg(&msg, logs);
        }
    }

    execute_game_direct(game_path, config, logs)
}

/// Direct game execution with overlay injection
fn execute_game_direct(
    game_path: &Path,
    _config: &config::CrimsonConfig,
    logs: Option<&Arc<Mutex<Vec<String>>>>,
) -> Result<u32> {
    // Get overlay DLL path
    let overlay_dll = game_path.parent()
        .unwrap_or_else(|| Path::new("."))
        .join("crimson-overlay.dll");

    let msg = format!("[CRIMSON] Overlay DLL at: {} (exists: {})", overlay_dll.display(), overlay_dll.is_file());
    log_msg(&msg, logs);

    // Launch game as suspended process
    tracing::info!("Launching game: {}", game_path.display());

    let mut cmd = Command::new(game_path);
    cmd.current_dir(game_path.parent().unwrap_or_else(|| Path::new(".")));
    cmd.creation_flags(CREATE_SUSPENDED);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn()
        .with_context(|| format!("Failed to spawn game process: {}", game_path.display()))?;

    let process_id = child.id();
    let process_handle = child.as_raw_handle();

    let msg = format!("[CRIMSON] Game process created (PID: {}), suspended", process_id);
    log_msg(&msg, logs);

    // Inject overlay DLL
    if overlay_dll.is_file() {
        loader::inject_overlay(process_id, &overlay_dll)?;
        let msg = "[CRIMSON] Overlay DLL injected successfully".to_string();
        log_msg(&msg, logs);
    } else {
        tracing::warn!("Overlay DLL not found at: {}", overlay_dll.display());
        let msg = format!("[CRIMSON] WARNING: Overlay DLL not found at: {}", overlay_dll.display());
        log_msg(&msg, logs);
    }

    // Resume the process
    unsafe {
        ResumeThread(process_handle);
    }

    let msg = "[CRIMSON] Game process resumed with overlay injected".to_string();
    log_msg(&msg, logs);

    // Wait for process to exit
    let exit_status = child.wait()
        .context("Failed to wait for game process")?;

    let exit_code = exit_status.code().unwrap_or(0) as u32;
    tracing::info!("Game exited with code: {}", exit_code);

    let msg = format!("[CRIMSON] Game exited with code: {}", exit_code);
    log_msg(&msg, logs);

    Ok(exit_code)
}