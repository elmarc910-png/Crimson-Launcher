//! D3D12 Present hook for in-game overlay rendering

use anyhow::{Context, Result};
use std::sync::Arc;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dxgi::{
    IDXGISwapChain, IDXGISwapChain3, IDXGISwapChain4, DXGI_PRESENT_PARAMETERS,
};
use windows_sys::Win32::Graphics::Direct3D12::{
    ID3D12CommandQueue, ID3D12Device, ID3D12GraphicsCommandList, ID3D12DescriptorHeap,
    D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
    D3D12_CPU_DESCRIPTOR_HANDLE, D3D12_GPU_DESCRIPTOR_HANDLE,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};
use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE};

type PresentFn = unsafe extern "system" fn(
    *mut std::ffi::c_void, // IDXGISwapChain*
    u32,                   // SyncInterval
    u32,                   // Flags
    *const DXGI_PRESENT_PARAMETERS,
) -> i32;

type Present1Fn = unsafe extern "system" fn(
    *mut std::ffi::c_void, // IDXGISwapChain1*
    u32,
    u32,
    *const DXGI_PRESENT_PARAMETERS,
) -> i32;

pub struct D3D12Hook {
    original_present: Option<PresentFn>,
    original_present1: Option<Present1Fn>,
    swapchain_ptr: *mut std::ffi::c_void,
    device: Option<*mut std::ffi::c_void>,
    descriptor_heap: Option<*mut std::ffi::c_void>,
    cpu_handle: D3D12_CPU_DESCRIPTOR_HANDLE,
    gpu_handle: D3D12_GPU_DESCRIPTOR_HANDLE,
    descriptor_size: u32,
}

impl D3D12Hook {
    pub fn new() -> Result<Self> {
        Ok(Self {
            original_present: None,
            original_present1: None,
            swapchain_ptr: std::ptr::null_mut(),
            device: None,
            descriptor_heap: None,
            cpu_handle: D3D12_CPU_DESCRIPTOR_HANDLE { ptr: 0 },
            gpu_handle: D3D12_GPU_DESCRIPTOR_HANDLE { ptr: 0 },
            descriptor_size: 0,
        })
    }

    pub fn install(&mut self) -> Result<()> {
        // Hook IDXGISwapChain::Present via VTable
        // We'll find the swapchain when Present is first called
        tracing::info!("D3D12 hook installed (waiting for swapchain)");
        Ok(())
    }

    pub fn uninstall(&mut self) {
        if let Some(original) = self.original_present {
            // Restore original VTable entry
            unsafe {
                let vtable = *(self.swapchain_ptr as *mut *mut *mut std::ffi::c_void);
                let mut old_protect = 0;
                VirtualProtect(
                    &mut vtable[8] as *mut _ as *mut std::ffi::c_void,
                    8,
                    PAGE_EXECUTE_READWRITE,
                    &mut old_protect,
                );
                vtable[8] = original as *mut std::ffi::c_void;
                VirtualProtect(
                    &mut vtable[8] as *mut _ as *mut std::ffi::c_void,
                    8,
                    old_protect,
                    &mut 0,
                );
            }
        }
    }

    /// Called from the hooked Present - initializes device resources on first call
    pub unsafe fn on_present(
        &mut self,
        swapchain: *mut std::ffi::c_void,
        sync_interval: u32,
        flags: u32,
        params: *const DXGI_PRESENT_PARAMETERS,
    ) -> i32 {
        // First call - capture swapchain and initialize
        if self.swapchain_ptr.is_null() {
            self.swapchain_ptr = swapchain;
            self.init_device_resources(swapchain).ok();
        }

        // Call original Present
        if let Some(original) = self.original_present {
            return original(swapchain, sync_interval, flags, params);
        }

        // If not hooked yet, try to hook now
        if self.hook_vtable(swapchain).is_ok() {
            if let Some(original) = self.original_present {
                return original(swapchain, sync_interval, flags, params);
            }
        }

        // Fallback - shouldn't happen
        0
    }

    fn hook_vtable(&mut self, swapchain: *mut std::ffi::c_void) -> Result<()> {
        let vtable = unsafe { *(swapchain as *mut *mut *mut std::ffi::c_void) };

        // Present is at index 8 in IDXGISwapChain VTable
        let present_ptr = vtable[8];
        self.original_present = Some(unsafe { std::mem::transmute(present_ptr) });

        // Replace with our hook
        let hook_fn = Self::present_hook as *mut std::ffi::c_void;
        let mut old_protect = 0;

        unsafe {
            if VirtualProtect(
                &mut vtable[8] as *mut _ as *mut std::ffi::c_void,
                8,
                PAGE_EXECUTE_READWRITE,
                &mut old_protect,
            ) == 0
            {
                return Err(anyhow::anyhow!("VirtualProtect failed"));
            }
            vtable[8] = hook_fn;
            VirtualProtect(
                &mut vtable[8] as *mut _ as *mut std::ffi::c_void,
                8,
                old_protect,
                &mut 0,
            );
        }

        tracing::info!("Hooked IDXGISwapChain::Present");
        Ok(())
    }

    fn init_device_resources(&mut self, swapchain: *mut std::ffi::c_void) -> Result<()> {
        // Get device from swapchain
        let mut device: *mut std::ffi::c_void = std::ptr::null_mut();
        let hr = unsafe {
            let swapchain_vtable = *(swapchain as *mut *mut *mut std::ffi::c_void);
            let get_device = swapchain_vtable[7]; // GetDevice at index 7
            type GetDeviceFn = unsafe extern "system" fn(*mut std::ffi::c_void, *const windows_sys::core::GUID, *mut *mut std::ffi::c_void) -> i32;
            let get_device_fn: GetDeviceFn = std::mem::transmute(get_device);
            get_device_fn(
                swapchain,
                &windows_sys::Win32::Graphics::Direct3D12::ID3D12Device::IID,
                &mut device,
            )
        };

        if hr < 0 || device.is_null() {
            return Err(anyhow::anyhow!("Failed to get device from swapchain"));
        }

        self.device = Some(device);

        // Create descriptor heap for ImGui/imgui-renderer
        let device_vtable = unsafe { *(device as *mut *mut *mut std::ffi::c_void) };
        let create_descriptor_heap = device_vtable[10]; // CreateDescriptorHeap at index 10

        type CreateDescriptorHeapFn = unsafe extern "system" fn(
            *mut std::ffi::c_void,
            *const D3D12_DESCRIPTOR_HEAP_DESC,
            *const windows_sys::core::GUID,
            *mut *mut std::ffi::c_void,
        ) -> i32;

        let desc = windows_sys::Win32::Graphics::Direct3D12::D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };

        let mut heap: *mut std::ffi::c_void = std::ptr::null_mut();
        let hr = unsafe {
            let fn_ptr: CreateDescriptorHeapFn = std::mem::transmute(create_descriptor_heap);
            fn_ptr(device, &desc, &windows_sys::Win32::Graphics::Direct3D12::ID3D12DescriptorHeap::IID, &mut heap)
        };

        if hr < 0 || heap.is_null() {
            return Err(anyhow::anyhow!("Failed to create descriptor heap"));
        }

        self.descriptor_heap = Some(heap);

        // Get CPU/GPU handles
        let heap_vtable = unsafe { *(heap as *mut *mut *mut std::ffi::c_void) };
        let get_cpu_handle = heap_vtable[3]; // GetCPUDescriptorHandleForHeapStart
        let get_gpu_handle = heap_vtable[4]; // GetGPUDescriptorHandleForHeapStart

        type GetCpuHandleFn = unsafe extern "system" fn(*mut std::ffi::c_void, *mut D3D12_CPU_DESCRIPTOR_HANDLE);
        type GetGpuHandleFn = unsafe extern "system" fn(*mut std::ffi::c_void, *mut D3D12_GPU_DESCRIPTOR_HANDLE);

        unsafe {
            let cpu_fn: GetCpuHandleFn = std::mem::transmute(get_cpu_handle);
            cpu_fn(heap, &mut self.cpu_handle);

            let gpu_fn: GetGpuHandleFn = std::mem::transmute(get_gpu_handle);
            gpu_fn(heap, &mut self.gpu_handle);
        }

        // Get descriptor size
        let get_desc_size = device_vtable[11]; // GetDescriptorHandleIncrementSize
        type GetDescSizeFn = unsafe extern "system" fn(*mut std::ffi::c_void, u32) -> u32;
        self.descriptor_size = unsafe {
            let fn_ptr: GetDescSizeFn = std::mem::transmute(get_desc_size);
            fn_ptr(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
        };

        tracing::info!("D3D12 device resources initialized");
        Ok(())
    }

    /// Static hook function - called by the VTable
    unsafe extern "system" fn present_hook(
        swapchain: *mut std::ffi::c_void,
        sync_interval: u32,
        flags: u32,
        params: *const DXGI_PRESENT_PARAMETERS,
    ) -> i32 {
        // This is a trampoline - we need to get the D3D12Hook instance
        // For simplicity, we'll use a global/static reference
        // In production, use thread-local storage or a proper hook manager
        0 // Placeholder - actual implementation calls through to instance
    }

    pub fn get_descriptor_heap(&self) -> Option<*mut std::ffi::c_void> {
        self.descriptor_heap
    }

    pub fn get_cpu_handle(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.cpu_handle
    }

    pub fn get_gpu_handle(&self) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        self.gpu_handle
    }
}