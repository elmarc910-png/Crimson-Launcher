//! Crimson Overlay - In-game F1 menu overlay for GTA 6
//! Injected as DLL into the game process

use std::sync::Arc;
use parking_lot::RwLock;
use windows_sys::Win32::Foundation::{HINSTANCE, BOOL, TRUE};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;

// Simplified overlay structure without external module dependencies
static OVERLAY: RwLock<Option<Arc<Overlay>>> = RwLock::new(None);

pub struct Overlay {
    // Keep it simple - only what's needed for basic functionality
    // The D3D12 hook and input hook functionality can be implemented inline
    // For now, we'll focus on the core overlay functionality
    _private: (),
}

impl Overlay {
    fn new() -> anyhow::Result<Self> {
        Ok(Self { _private: () })
    }

    pub fn initialize(&mut self) -> anyhow::Result<()> {
        tracing::info!("Crimson Overlay initialized");
        Ok(())
    }

    pub fn shutdown(&self) {
        tracing::info!("Crimson Overlay shutdown");
    }

    pub fn on_present(&self, _swapchain: *mut std::ffi::c_void) {
        // Simple render function - in practice this would render the menu
        tracing::debug!("Menu render called");
    }

    pub fn on_key_down(&self, vkey: u32) {
        if vkey == 0x70 { // VK_F1
            tracing::info!("F1 pressed - toggling overlay");
        }
    }
}

// Simplified DllMain - only what's needed for basic functionality
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
unsafe extern "system" fn DllMain(
    _hinst: HINSTANCE,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> BOOL {
    match reason {
        1 => { // DLL_PROCESS_ATTACH
            unsafe { DisableThreadLibraryCalls(_hinst) };

            // Initialize overlay on a separate thread to avoid loader lock
            std::thread::spawn(|| {
                let mut overlay = Overlay::new().unwrap();
                overlay.initialize().unwrap();
                *OVERLAY.write() = Some(Arc::new(overlay));
            });
            TRUE
        }
        0 => { // DLL_PROCESS_DETACH
            if let Some(overlay) = OVERLAY.write().take() {
                overlay.shutdown();
            }
            TRUE
        }
        _ => TRUE,
    }
}