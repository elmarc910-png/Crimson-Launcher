//! Runtime - thread setup, TLS callbacks, entry point execution

use anyhow::{Context, Result, bail};
use std::sync::Arc;
use std::thread;
use crate::loader::{LoadedImage, DLL_PROCESS_ATTACH};

/// Run the game - main entry point after all imports are bound
pub fn run_game(
    main_image: LoadedImage,
    title_dlls: Vec<(String, LoadedImage)>,
) -> Result<u32> {
    // Attach all title DLLs first (dependencies first)
    for (name, dll) in &title_dlls {
        tracing::info!("Attaching DLL: {}", name);
        unsafe { dll.attach() }.with_context(|| format!("Attaching {}", name))?;
    }

    // Run main image TLS callbacks
    tracing::info!("Running main image TLS callbacks");
    unsafe { main_image.run_tls_callbacks(DLL_PROCESS_ATTACH) };

    // Get entry point
    if main_image.info.entry_point == 0 {
        bail!("Main image has no entry point");
    }

    let stack_size = usize::try_from(main_image.info.stack_reserve)
        .unwrap_or(usize::MAX)
        .max(1 << 20); // At least 1MB

    tracing::info!(
        entry = format_args!("{:#x}", main_image.info.entry_point),
        base = format_args!("{:#x}", main_image.base()),
        stack_size = stack_size,
        "Starting game main thread"
    );

    // Spawn main thread with game's stack size
    let main_arc = Arc::new(main_image);
    let title_dlls_arc: Arc<Vec<(String, LoadedImage)>> = Arc::new(title_dlls);
    let title_dlls_for_cleanup = title_dlls_arc.clone();

    let handle = thread::Builder::new()
        .name("game-main".into())
        .stack_size(stack_size)
        .spawn(move || {
            // Attach DLLs on this thread
            for (name, dll) in title_dlls_arc.iter() {
                if let Err(e) = unsafe { dll.attach() } {
                    tracing::error!("Failed to attach {}: {}", name, e);
                    return Err(e);
                }
            }

            // Run TLS callbacks on main thread
            unsafe { main_arc.run_tls_callbacks(DLL_PROCESS_ATTACH) };

            // Call entry point
            type EntryPoint = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
            let entry: EntryPoint = unsafe {
                std::mem::transmute(main_arc.base() + main_arc.info.entry_point as usize)
            };

            tracing::info!("Calling game entry point");
            let result = unsafe { entry(std::ptr::null_mut()) };

            tracing::info!("Game exited with code: {}", result);
            Ok(result)
        })
        .context("Failed to spawn main thread")?;

    // Wait for game to exit
    let exit_code = handle.join()
        .map_err(|_| anyhow::anyhow!("Main thread panicked"))??;

    // Cleanup - detach DLLs (in reverse order)
    for (name, dll) in title_dlls_for_cleanup.iter().rev() {
        tracing::info!("Detaching DLL: {}", name);
        unsafe { dll.detach() };
    }

    Ok(exit_code)
}

/// Thread notification - called when threads are created/destroyed
pub mod threads {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use crate::loader::LoadedImage;

    // Using a simpler approach without lazy_static if it's not available
    static THREAD_CALLBACKS: Mutex<Option<HashMap<usize, Vec<Arc<LoadedImage>>>>> = Mutex::new(None);

    // Simplified initialization
    fn get_map() -> &'static Mutex<Option<HashMap<usize, Vec<Arc<LoadedImage>>>>> {
        &THREAD_CALLBACKS
    }

    /// Called when a new thread starts - notify all attached images
    pub fn thread_started(thread_id: usize, images: &[Arc<LoadedImage>]) {
        let mut map_opt = get_map().lock().unwrap();
        if map_opt.is_none() {
            *map_opt = Some(HashMap::new());
        }
        if let Some(map) = map_opt.as_mut() {
            map.insert(thread_id, images.to_vec());
        }
    }

    /// Called when a thread ends
    pub fn thread_ended(thread_id: usize) {
        let mut map_opt = get_map().lock().unwrap();
        if let Some(map) = map_opt.as_mut() {
            map.remove(&thread_id);
        }
    }

    /// Disable thread notifications (for performance)
    pub fn disable() {
        // No-op in this simplified implementation
    }
}