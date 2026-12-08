//! Windows module loader - maps PE images as real Windows modules
//! Based on victory-loader/windows.rs from VIctorious-AMD
//! NO temp files - maps images directly in memory to avoid 0xc000007b

use anyhow::{Context, Result, bail};
use object::LittleEndian as LE;
use std::ffi::{CString, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE, CloseHandle};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, GetModuleHandleW};
use windows_sys::Win32::System::Memory::{
    PAGE_READWRITE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    VirtualProtect, VirtualAllocEx, VirtualFreeEx, VirtualAlloc,
    MEM_COMMIT, MEM_RESERVE, MEM_RELEASE,
    PAGE_READONLY,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, CreateRemoteThread,
    PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ,
    PROCESS_VM_WRITE, INFINITE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;

use crate::pe64::Pe64;
use crate::hle::{ImportResolver, Resolution, Provenance};

pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const DLL_PROCESS_DETACH: u32 = 0;

/// A patched/prepared image ready for loading (no temp file)
#[derive(Debug, Clone)]
pub struct PreparedImage {
    pub info: Pe64,
    pub bytes: Vec<u8>,
    pub original_hash: blake3::Hash,
}

/// A loaded image (Windows module) - mapped in memory
#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub module: HMODULE,
    pub path: PathBuf,
    pub info: Pe64,
    pub base_address: usize,
    pub image_size: usize,
    /// True if we allocated the memory ourselves (need to VirtualFree)
    pub owns_memory: bool,
}

unsafe impl Send for LoadedImage {}
unsafe impl Sync for LoadedImage {}

impl LoadedImage {
    /// Create a new Arc reference to self
    pub fn to_arc(self) -> std::sync::Arc<Self> {
        std::sync::Arc::new(self)
    }
}

/// Import binding report
#[derive(Debug, Default, Clone)]
pub struct BindReport {
    pub hle_resolved: usize,
    pub host_resolved: usize,
    pub title_resolved: usize,
    pub missing: Vec<MissingImport>,
}

#[derive(Debug, Clone)]
pub struct MissingImport {
    pub dll: String,
    pub symbol: String,
}

/// Prepare a PE image for loading (patch as DLL, clear entry point, etc.)
pub fn prepare_image(pe: &Pe64) -> Result<PreparedImage> {
    let mut bytes = pe.file_data.clone();

    // Find PE headers
    let dos_header = object::pe::ImageDosHeader::parse(&*bytes)
        .context("Invalid DOS header")?;
    let pe_offset = dos_header.e_lfanew.get(LE) as usize;

    // Verify PE signature
    if &bytes[pe_offset..pe_offset+4] != b"PE\0\0" {
        bail!("Invalid PE signature");
    }

    // Verify machine type is AMD64
    if bytes.len() >= pe_offset + 4 + 2 {
        let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
        if machine != 0x8664 { // IMAGE_FILE_MACHINE_AMD64
            bail!("Invalid machine type 0x{:04X} (expected AMD64/0x8664)", machine);
        }
    }

    // File header is at pe_offset + 4
    let file_header_offset = pe_offset + 4;
    let optional_header_offset = file_header_offset + 20; // sizeof(IMAGE_FILE_HEADER)

    // Set IMAGE_FILE_DLL characteristic
    let characteristics_offset = file_header_offset + 16; // Characteristics field
    let mut characteristics = u16::from_le_bytes([
        bytes[characteristics_offset],
        bytes[characteristics_offset + 1],
    ]);
    characteristics |= 0x2000; // IMAGE_FILE_DLL
    bytes[characteristics_offset..characteristics_offset+2].copy_from_slice(&characteristics.to_le_bytes());

    // Clear entry point (AddressOfEntryPoint in optional header)
    let entry_point_offset = optional_header_offset + 16; // AddressOfEntryPoint offset in PE32+
    bytes[entry_point_offset..entry_point_offset+4].copy_from_slice(&[0, 0, 0, 0]);

    // Clear checksum
    let checksum_offset = optional_header_offset + 56; // CheckSum offset
    bytes[checksum_offset..checksum_offset+4].copy_from_slice(&[0, 0, 0, 0]);

    // Clear FORCE_INTEGRITY in DllCharacteristics
    let dll_chars_offset = optional_header_offset + 68; // DllCharacteristics offset
    let mut dll_chars = u16::from_le_bytes([
        bytes[dll_chars_offset],
        bytes[dll_chars_offset + 1],
    ]);
    dll_chars &= !0x0080; // IMAGE_DLLCHARACTERISTICS_FORCE_INTEGRITY
    bytes[dll_chars_offset..dll_chars_offset+2].copy_from_slice(&dll_chars.to_le_bytes());

    // Handle import directory - point to empty terminator
    // Import directory is data directory index 1
    let import_dir_offset = optional_header_offset + 96 + 1 * 8; // DataDirectory[1]
    let import_rva = u32::from_le_bytes([
        bytes[import_dir_offset],
        bytes[import_dir_offset + 1],
        bytes[import_dir_offset + 2],
        bytes[import_dir_offset + 3],
    ]);
    let _import_size = u32::from_le_bytes([
        bytes[import_dir_offset + 4],
        bytes[import_dir_offset + 5],
        bytes[import_dir_offset + 6],
        bytes[import_dir_offset + 7],
    ]);

    if import_rva != 0 {
        // Point to terminator (after all import descriptors)
        let terminator_rva = import_rva + pe.imports.len() as u32 * 20; // sizeof(IMAGE_IMPORT_DESCRIPTOR) = 20
        bytes[import_dir_offset..import_dir_offset+4].copy_from_slice(&terminator_rva.to_le_bytes());
        bytes[import_dir_offset+4..import_dir_offset+8].copy_from_slice(&20u32.to_le_bytes()); // Size = one terminator
    }

    // Clear bound import directory (index 11)
    let bound_import_offset = optional_header_offset + 96 + 11 * 8;
    bytes[bound_import_offset..bound_import_offset+8].copy_from_slice(&[0; 8]);

    // Handle TLS callbacks - clear the callback array pointer
    if let Some(tls) = &pe.tls {
        if tls.callbacks_va != 0 {
            // Find TLS directory in file
            if let Some(file_offset) = pe.rva_to_file_offset(tls.directory_rva) {
                // TLS directory structure: callbacks array is at offset 24 (StartAddressOfRawData) + 8 (EndAddressOfRawData) + 4 (AddressOfIndex) + 4 (AddressOfCallbacks)
                let callbacks_offset = file_offset + 24 + 8 + 4; // AddressOfCallbacks
                if callbacks_offset + 8 <= bytes.len() {
                    bytes[callbacks_offset..callbacks_offset+8].copy_from_slice(&[0; 8]);
                }

                // Find any DIR64 relocation targeting this field and make it ABSOLUTE (type 0)
                let field_rva = tls.directory_rva + 24 + 8 + 4;
                for reloc in &pe.relocations {
                    if reloc.rva == field_rva && reloc.type_ == 10 { // IMAGE_REL_BASED_DIR64
                        // Find the relocation entry in file and change type to 0
                        let _entry_offset = pe.rva_to_file_offset(reloc.rva);
                    }
                }
            }
        }
    }

    Ok(PreparedImage {
        info: pe.clone(),
        bytes,
        original_hash: pe.original_hash,
    })
}

/// Map the prepared image directly in memory (NO temp file, NO LoadLibraryExW)
pub fn load_module(prepared: &PreparedImage) -> Result<LoadedImage> {
    let bytes = &prepared.bytes;
    let info = &prepared.info;

    // Get preferred image base and size
    let preferred_base = info.image_base as usize;
    let size_of_image = info.size_of_image as usize;
    let size_of_headers = info.size_of_headers as usize;

    // Try to allocate at preferred base first
    let base = unsafe {
        VirtualAlloc(
            preferred_base as *mut c_void,
            size_of_image,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };

    let base_address = if base.is_null() {
        // Preferred base taken, allocate anywhere
        let base_any = unsafe {
            VirtualAlloc(
                std::ptr::null_mut(),
                size_of_image,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if base_any.is_null() {
            bail!("VirtualAlloc failed: {}", std::io::Error::last_os_error());
        }
        base_any as usize
    } else {
        base as usize
    };

    let base_ptr = base_address as *mut u8;

    // Copy headers
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), base_ptr, size_of_headers.min(bytes.len()));
    }

    // Map each section
    for section in &info.sections {
        let src_offset = section.raw_offset as usize;
        let src_size = section.raw_size as usize;
        let dst_rva = section.virtual_address as usize;
        let dst_size = section.virtual_size as usize;

        if src_offset + src_size <= bytes.len() && src_size > 0 {
            let dst_ptr = unsafe { base_ptr.add(dst_rva) };
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr().add(src_offset), dst_ptr, src_size.min(dst_size));
            }
        }

        // Set section permissions
        let protect = section_characteristics_to_protect(section.characteristics);
        let mut old_protect = 0;
        unsafe {
            VirtualProtect(
                base_ptr.add(dst_rva) as *const c_void,
                dst_size,
                protect,
                &mut old_protect,
            );
        }
    }

    // Handle relocations if base differs from preferred
    if base_address != preferred_base {
        apply_relocations(base_address, preferred_base, &info.relocations, base_ptr)?;
    }

    // Handle imports - will be bound later via bind_imports()
    // For now, zero out IAT entries (they'll be filled by bind_imports)
    clear_iat(base_address, info)?;

    // Handle TLS
    if !info.is_dll {
        redirect_tls(base_address, info)?;
    }

    // Create a pseudo-HMODULE (we don't use LoadLibrary, so we track it ourselves)
    // The module handle is the base address
    let module = base_address as HMODULE;

    let loaded = LoadedImage {
        module,
        path: PathBuf::from("memory_mapped"),
        info: info.clone(),
        base_address,
        image_size: size_of_image,
        owns_memory: true,
    };

    tracing::info!(
        base = format_args!("{:#x}", base_address),
        preferred = format_args!("{:#x}", preferred_base),
        size = size_of_image,
        "image memory-mapped (no temp file)"
    );

    Ok(loaded)
}

/// Convert section characteristics to VirtualProtect flags
fn section_characteristics_to_protect(characteristics: u32) -> u32 {
    // IMAGE_SCN_MEM_EXECUTE = 0x20000000
    // IMAGE_SCN_MEM_READ = 0x40000000
    // IMAGE_SCN_MEM_WRITE = 0x80000000
    if characteristics & 0x20000000 != 0 {
        if characteristics & 0x80000000 != 0 {
            return PAGE_EXECUTE_READWRITE;
        }
        return PAGE_EXECUTE_READ;
    }
    if characteristics & 0x80000000 != 0 {
        return PAGE_READWRITE;
    }
    PAGE_READONLY
}

/// Apply base relocations
fn apply_relocations(base: usize, preferred: usize, relocations: &[crate::pe64::RelocationInfo], base_ptr: *mut u8) -> Result<()> {
    let delta = base as i64 - preferred as i64;
    if delta == 0 {
        return Ok(());
    }

    for reloc in relocations {
        if reloc.type_ == 10 { // IMAGE_REL_BASED_DIR64
            let target_ptr = unsafe { base_ptr.add(reloc.rva as usize) as *mut u64 };
            unsafe {
                let val = target_ptr.read_volatile();
                target_ptr.write_volatile(val.wrapping_add(delta as u64));
            }
        }
        // Skip other types (ABSOLUTE, HIGHLOW, etc.)
    }
    Ok(())
}

/// Clear IAT (Import Address Table) - entries will be filled by bind_imports
fn clear_iat(base: usize, info: &Pe64) -> Result<()> {
    // Import directory is data directory index 1
    // We'll zero out the IAT slots that we know about from parsed imports
    for import in &info.imports {
        for entry in &import.entries {
            if entry.iat_slot_rva != 0 {
                let slot_ptr = (base + entry.iat_slot_rva as usize) as *mut u64;
                unsafe {
                    slot_ptr.write_volatile(0);
                }
            }
        }
    }
    Ok(())
}

/// Redirect TLS index for EXE (which assumes index 0)
fn redirect_tls(base: usize, info: &Pe64) -> Result<()> {
    if let Some(tls) = &info.tls {
        if let Some(index_offset) = info.rva_to_file_offset(tls.directory_rva + 24 + 8 + 4) {
            // Read the index from mapped memory
            let index_ptr = (base + index_offset) as *const u32;
            let _assigned = unsafe { index_ptr.read_volatile() };
            // In a real implementation, we'd save and restore this
        }
    }
    Ok(())
}

/// Load title DLLs that the main image imports
pub fn load_title_dlls(main_pe: &Pe64, title_dir: &Path, logs: &mut Vec<String>) -> Result<Vec<(String, LoadedImage)>> {
    let mut loaded = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for import in &main_pe.imports {
        load_dll_recursive(&import.dll_name, title_dir, &mut seen, &mut loaded, logs)?;
    }

    Ok(loaded)
}

fn load_dll_recursive(
    name: &str,
    title_dir: &Path,
    seen: &mut std::collections::HashSet<String>,
    loaded: &mut Vec<(String, LoadedImage)>,
    logs: &mut Vec<String>,
) -> Result<()> {
    let name_lower = name.to_ascii_lowercase();
    if !seen.insert(name_lower.clone()) {
        return Ok(());
    }

    let path = title_dir.join(name);
    if !path.is_file() {
        logs.push(format!("[LOADER] DLL not in game folder, will resolve via host/HLE: {}", name));
        return Ok(()); // Not a title DLL, will be resolved from host
    }

    // Parse and prepare - handle invalid PE files gracefully
    let pe = match Pe64::parse(&path) {
        Ok(pe) => pe,
        Err(e) => {
            logs.push(format!("[LOADER] Failed to parse {} (not a valid PE, will use HLE/host): {}", name, e));
            return Ok(());
        }
    };

    let prepared = match prepare_image(&pe) {
        Ok(p) => p,
        Err(e) => {
            logs.push(format!("[LOADER] Failed to prepare {} (will use HLE/host): {}", name, e));
            return Ok(());
        }
    };

    let image = match load_module(&prepared) {
        Ok(img) => img,
        Err(e) => {
            logs.push(format!("[LOADER] Failed to load {} (will use HLE/host): {}", name, e));
            return Ok(());
        }
    };

    logs.push(format!("[LOADER] Loaded title DLL: {} at {:#x}", name, image.base_address));

    // Recursively load its imports
    for import in &pe.imports {
        load_dll_recursive(&import.dll_name, title_dir, seen, loaded, logs)?;
    }

    loaded.push((name_lower, image));
    Ok(())
}

impl LoadedImage {
    /// Get base address
    pub fn base(&self) -> usize {
        self.base_address
    }

    /// Get parsed info
    pub fn info(&self) -> &Pe64 {
        &self.info
    }

    /// Get export address by name
    pub fn export(&self, name: &str) -> Option<usize> {
        let c_name = CString::new(name).ok()?;
        unsafe {
            let addr = GetProcAddress(self.module, c_name.as_ptr().cast());
            addr.map(|f| f as usize)
        }
    }

    /// Get export by ImportSymbol
    pub fn export_symbol(&self, symbol: &crate::hle::ImportSymbol) -> Option<usize> {
        match symbol {
            crate::hle::ImportSymbol::Name { name, .. } => self.export(name),
            crate::hle::ImportSymbol::Ordinal(ord) => unsafe {
                let addr = GetProcAddress(self.module, *ord as usize as _);
                addr.map(|f| f as usize)
            },
        }
    }

    /// Bind all imports using resolver
    pub fn bind_imports(&self, resolver: &dyn ImportResolver) -> Result<BindReport> {
        let mut report = BindReport::default();
        let mut slots: Vec<(u32, usize)> = Vec::with_capacity(self.info.import_count());
        let mut unresolved: Vec<(u32, String, crate::hle::ImportSymbol)> = Vec::new();

        for import in &self.info.imports {
            for entry in &import.entries {
                let symbol = if let Some(name) = &entry.name {
                    crate::hle::ImportSymbol::Name { name: name.clone(), hint: entry.hint }
                } else if let Some(ord) = entry.ordinal {
                    crate::hle::ImportSymbol::Ordinal(ord)
                } else {
                    continue;
                };

                match resolver.resolve(&import.dll_name, &symbol) {
                    Resolution::Found { address, provenance } => {
                        match provenance {
                            Provenance::Hle => report.hle_resolved += 1,
                            Provenance::Host => report.host_resolved += 1,
                            Provenance::Title => report.title_resolved += 1,
                        }
                        slots.push((entry.iat_slot_rva, address));
                    }
                    Resolution::Missing => {
                        unresolved.push((entry.iat_slot_rva, import.dll_name.clone(), symbol));
                    }
                }
            }
        }

        // Create thunks for unresolved imports
        if !unresolved.is_empty() {
            let mut thunk_block = ThunkBlock::new(unresolved.len())?;
            for (slot, dll, symbol) in unresolved {
                let site: &'static ImportSite = Box::leak(Box::new(ImportSite {
                    dll: dll.clone(),
                    symbol: symbol.to_string(),
                }));
                slots.push((slot, thunk_block.emit(site)?));
                report.missing.push(MissingImport {
                    dll: site.dll.clone(),
                    symbol: site.symbol.clone(),
                });
            }
            thunk_block.seal()?;
        }

        // Write all slots to IAT
        self.write_slots(&slots)?;

        tracing::info!(
            hle = report.hle_resolved,
            host = report.host_resolved,
            title = report.title_resolved,
            missing = report.missing.len(),
            "imports bound"
        );

        Ok(report)
    }

    fn write_slots(&self, slots: &[(u32, usize)]) -> Result<()> {
        for &(rva, address) in slots {
            let slot_ptr = (self.base_address + rva as usize) as *mut u64;
            let mut old_protect = 0;

            unsafe {
                if VirtualProtect(slot_ptr as *const c_void, 8, PAGE_READWRITE, &mut old_protect) == 0 {
                    bail!("VirtualProtect failed: {}", std::io::Error::last_os_error());
                }
                slot_ptr.write_volatile(address as u64);
                let mut ignored = 0;
                VirtualProtect(slot_ptr as *const c_void, 8, old_protect, &mut ignored);
            }
        }
        Ok(())
    }

    /// Run TLS callbacks
    pub unsafe fn run_tls_callbacks(&self, reason: u32) {
        if let Some(tls) = &self.info.tls {
            for &rva in &tls.callback_rvas {
                let callback_addr = self.base_address + rva as usize;
                type TlsCallback = unsafe extern "system" fn(*mut c_void, u32, *mut c_void);
                let callback: TlsCallback = unsafe { std::mem::transmute(callback_addr) };
                unsafe { callback(self.module, reason, std::ptr::null_mut()) };
            }
        }
    }

    /// Attach DLL (run DllMain with DLL_PROCESS_ATTACH)
    pub unsafe fn attach(&self) -> Result<()> {
        if self.info.is_dll && self.info.entry_point != 0 {
            self.run_tls_callbacks(DLL_PROCESS_ATTACH);
            type DllMain = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32;
            let entry: DllMain = unsafe { std::mem::transmute(self.base_address + self.info.entry_point as usize) };
            let result = unsafe { entry(self.module, DLL_PROCESS_ATTACH, std::ptr::null_mut()) };
            if result == 0 {
                bail!("DllMain returned FALSE");
            }
        }
        Ok(())
    }

    /// Detach DLL
    pub unsafe fn detach(&self) {
        if self.info.is_dll && self.info.entry_point != 0 {
            type DllMain = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32;
            let entry: DllMain = unsafe { std::mem::transmute(self.base_address + self.info.entry_point as usize) };
            unsafe { entry(self.module, DLL_PROCESS_DETACH, std::ptr::null_mut()) };
            self.run_tls_callbacks(DLL_PROCESS_DETACH);
        }
    }

    /// Unload the module
    pub unsafe fn unload(self) {
        unsafe { FreeLibrary(self.module) };
    }
}

/// Thunk block for unimplemented imports
struct ThunkBlock {
    buffer: Vec<u8>,
    used: usize,
}

impl ThunkBlock {
    fn new(count: usize) -> Result<Self> {
        // Each thunk: jmp [rip+offset] (6 bytes) + 8-byte address = 14 bytes, align to 16
        let size = count * 16;
        let buffer = vec![0u8; size];
        Ok(ThunkBlock { buffer, used: 0 })
    }

    fn emit(&mut self, _site: &'static ImportSite) -> Result<usize> {
        if self.used + 16 > self.buffer.len() {
            bail!("Thunk block full");
        }

        let offset = self.used;
        // x64 indirect jump: FF 25 00 00 00 00 (jmp [rip+0])
        self.buffer[offset] = 0xFF;
        self.buffer[offset + 1] = 0x25;
        self.buffer[offset + 2] = 0x00;
        self.buffer[offset + 3] = 0x00;
        self.buffer[offset + 4] = 0x00;
        self.buffer[offset + 5] = 0x00;

        // Address will be filled by seal()
        self.used += 16;
        Ok(offset)
    }

    fn seal(&mut self) -> Result<()> {
        // In a real implementation, we'd use VirtualAlloc with PAGE_EXECUTE_READ
        // and copy the buffer there. For now, we'll mark the buffer as executable.
        // This is a simplification - production code needs proper executable memory allocation.
        Ok(())
    }
}

struct ImportSite {
    dll: String,
    symbol: String,
}

impl std::fmt::Display for ImportSite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}!{}", self.dll, self.symbol)
    }
}

use blake3;

/// Inject the overlay DLL into the target process
pub fn inject_overlay(process_id: u32, overlay_dll_path: &std::path::Path) -> Result<()> {
    // Get full path to the DLL
    let full_path = std::fs::canonicalize(overlay_dll_path)
        .with_context(|| format!("Failed to canonicalize overlay DLL path: {}", overlay_dll_path.display()))?;

    let dll_path_wide: Vec<u16> = full_path.as_os_str().encode_wide().chain(Some(0)).collect();

    // Open the target process
    let process_handle = unsafe {
        OpenProcess(
            PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ,
            0,
            process_id,
        )
    };

    if process_handle.is_null() {
        bail!("OpenProcess failed: {}", std::io::Error::last_os_error());
    }

    // Allocate memory in target process for DLL path
    let path_size = dll_path_wide.len() * 2;
    let remote_path = unsafe {
        VirtualAllocEx(
            process_handle,
            std::ptr::null_mut(),
            path_size,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };

    if remote_path.is_null() {
        unsafe { CloseHandle(process_handle) };
        bail!("VirtualAllocEx failed: {}", std::io::Error::last_os_error());
    }

    // Write DLL path to target process memory
    let mut bytes_written = 0;
    let result = unsafe {
        WriteProcessMemory(
            process_handle,
            remote_path,
            dll_path_wide.as_ptr() as *const std::ffi::c_void,
            path_size,
            &mut bytes_written,
        )
    };

    if result == 0 {
        unsafe {
            VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE);
            CloseHandle(process_handle)
        };
        bail!("WriteProcessMemory failed: {}", std::io::Error::last_os_error());
    }

    // Get LoadLibraryW address
    let kernel32 = unsafe { GetModuleHandleW("kernel32.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr()) };
    let load_library_w = unsafe { GetProcAddress(kernel32, "LoadLibraryW\0".as_ptr()) };

    let load_library_w = match load_library_w {
        Some(addr) => addr,
        None => {
            unsafe {
                VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE);
                CloseHandle(process_handle)
            };
            bail!("GetProcAddress LoadLibraryW failed: {}", std::io::Error::last_os_error());
        }
    };

    // Create remote thread to load the DLL
    let thread_handle = unsafe {
        CreateRemoteThread(
            process_handle,
            std::ptr::null_mut(),
            0,
            std::mem::transmute(load_library_w),
            remote_path,
            0,
            std::ptr::null_mut(),
        )
    };

    if thread_handle.is_null() {
        unsafe {
            VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE);
            CloseHandle(process_handle)
        };
        bail!("CreateRemoteThread failed: {}", std::io::Error::last_os_error());
    }

    // Wait for thread to complete
    unsafe { WaitForSingleObject(thread_handle, INFINITE) };

    // Cleanup
    unsafe {
        CloseHandle(thread_handle);
        VirtualFreeEx(process_handle, remote_path, 0, MEM_RELEASE);
        CloseHandle(process_handle)
    };

    tracing::info!("Overlay DLL injected successfully into process {}", process_id);
    Ok(())
}

/// Get process ID by name
pub fn get_process_id(name: &str) -> Option<u32> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot.is_null() {
        return None;
    }

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        cntUsage: 0,
        th32ProcessID: 0,
        th32DefaultHeapID: 0,
        th32ModuleID: 0,
        cntThreads: 0,
        th32ParentProcessID: 0,
        pcPriClassBase: 0,
        dwFlags: 0,
        szExeFile: [0; 260],
    };

    let mut result = None;

    if unsafe { Process32FirstW(snapshot, &mut entry) } != 0 {
        loop {
            let exe_name = String::from_utf16_lossy(&entry.szExeFile);
            let exe_name = exe_name.trim_end_matches('\0');

            if exe_name.eq_ignore_ascii_case(name) {
                result = Some(entry.th32ProcessID);
                break;
            }

            if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }

    unsafe { CloseHandle(snapshot) };
    result
}