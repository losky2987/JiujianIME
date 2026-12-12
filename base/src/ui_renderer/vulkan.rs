//! The Vulkan 1.0 and Win32 WSI bindings used by the renderer.

use std::ffi::{CStr, c_char, c_void};
use std::{io, mem, ptr};

pub(super) type Handle = *mut c_void;
pub(super) type ResultCode = i32;
pub(super) const NULL: Handle = ptr::null_mut();
pub(super) const SUCCESS: ResultCode = 0;
pub(super) const NOT_READY: ResultCode = 1;
pub(super) const TIMEOUT: ResultCode = 2;
pub(super) const INCOMPLETE: ResultCode = 5;
pub(super) const SUBOPTIMAL: ResultCode = 1000001003;
pub(super) const OUT_OF_DATE: ResultCode = -1000001004;
pub(super) const FORMAT_RGBA: u32 = 37;
pub(super) const FORMAT_BGRA: u32 = 44;
pub(super) const FORMAT_RGBA_SRGB: u32 = 43;
pub(super) const FORMAT_BGRA_SRGB: u32 = 50;
pub(super) const DESIRED_FORMATS: [u32; 4] =
    [FORMAT_BGRA, FORMAT_RGBA, FORMAT_BGRA_SRGB, FORMAT_RGBA_SRGB];
pub(super) const COLOR_ASPECT: u32 = 1;
pub(super) const USAGE_TRANSFER_SRC: u32 = 1;
pub(super) const USAGE_TRANSFER_DST: u32 = 2;
pub(super) const BLIT_LINEAR_FEATURES: u32 = 0x400 | 0x800 | 0x1000;
pub(super) const ACCESS_TRANSFER_READ: u32 = 0x800;
pub(super) const ACCESS_TRANSFER_WRITE: u32 = 0x1000;
pub(super) const STAGE_TOP: u32 = 0x1;
pub(super) const STAGE_TRANSFER: u32 = 0x1000;
pub(super) const STAGE_BOTTOM: u32 = 0x2000;
pub(super) const LAYOUT_UNDEFINED: u32 = 0;
pub(super) const LAYOUT_TRANSFER_SRC: u32 = 6;
pub(super) const LAYOUT_TRANSFER_DST: u32 = 7;
pub(super) const LAYOUT_PRESENT: u32 = 1000001002;

macro_rules! layout {
    ($name:ident { $($field:ident: $ty:ty),* $(,)? }) => {
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        pub(super) struct $name { $(pub(super) $field: $ty),* }
    };
}

macro_rules! info {
    ($name:ident = $id:literal { $($field:ident: $ty:ty),* $(,)? }) => {
        layout!($name { structure_type: u32, next: *const c_void, $($field: $ty),* });

        impl $name {
            pub(super) fn new() -> Self {
                Self { structure_type: $id, ..Self::default() }
            }
        }
    };
}

layout!(Extent {
    width: u32,
    height: u32
});
layout!(Extent3 {
    width: u32,
    height: u32,
    depth: u32
});
layout!(Offset3 {
    x: i32,
    y: i32,
    z: i32
});
layout!(SurfaceFormat {
    format: u32,
    color_space: u32
});
layout!(SurfaceCapabilities {
    min_images: u32,
    max_images: u32,
    current_extent: Extent,
    min_extent: Extent,
    max_extent: Extent,
    max_layers: u32,
    supported_transforms: u32,
    current_transform: u32,
    composite_alpha: u32,
    usage: u32
});
layout!(QueueProperties {
    flags: u32,
    count: u32,
    timestamp_bits: u32,
    granularity: Extent3
});
layout!(FormatProperties {
    linear: u32,
    optimal: u32,
    buffer: u32
});
layout!(ImageProperties {
    max_extent: Extent3,
    max_levels: u32,
    max_layers: u32,
    sample_counts: u32,
    max_resource_size: u64
});
layout!(MemoryType {
    flags: u32,
    heap: u32
});
layout!(MemoryHeap {
    size: u64,
    flags: u32
});
layout!(MemoryProperties {
    type_count: u32,
    types: [MemoryType; 32],
    heap_count: u32,
    heaps: [MemoryHeap; 16]
});
layout!(MemoryRequirements {
    size: u64,
    alignment: u64,
    type_bits: u32
});
layout!(SubresourceRange {
    aspect: u32,
    base_mip: u32,
    levels: u32,
    base_layer: u32,
    layers: u32
});
layout!(SubresourceLayers {
    aspect: u32,
    mip: u32,
    base_layer: u32,
    layers: u32
});
layout!(BufferImageCopy {
    offset: u64,
    row_length: u32,
    image_height: u32,
    subresource: SubresourceLayers,
    image_offset: Offset3,
    extent: Extent3
});
layout!(ImageBlit {
    source: SubresourceLayers,
    source_offsets: [Offset3; 2],
    destination: SubresourceLayers,
    destination_offsets: [Offset3; 2]
});

info!(InstanceInfo = 1 {
    flags: u32, application: *const c_void, layers: u32, layer_names: *const *const c_char,
    extensions: u32, extension_names: *const *const c_char
});
info!(QueueInfo = 2 { flags: u32, family: u32, count: u32, priorities: *const f32 });
info!(DeviceInfo = 3 {
    flags: u32, queue_count: u32, queues: *const QueueInfo, layers: u32,
    layer_names: *const *const c_char, extensions: u32, extension_names: *const *const c_char,
    features: *const c_void
});
info!(SubmitInfo = 4 {
    wait_count: u32, waits: *const Handle, wait_stages: *const u32,
    command_count: u32, commands: *const Handle, signal_count: u32, signals: *const Handle
});
info!(MemoryInfo = 5 { size: u64, memory_type: u32 });
info!(FenceInfo = 8 { flags: u32 });
info!(BufferInfo = 12 {
    flags: u32, size: u64, usage: u32, sharing: u32, family_count: u32, families: *const u32
});
info!(ImageInfo = 14 {
    flags: u32, image_type: u32, format: u32, extent: Extent3, levels: u32, layers: u32,
    samples: u32, tiling: u32, usage: u32, sharing: u32, family_count: u32, families: *const u32,
    initial_layout: u32
});
info!(CommandPoolInfo = 39 { flags: u32, family: u32 });
info!(CommandAllocateInfo = 40 { pool: Handle, level: u32, count: u32 });
info!(CommandBeginInfo = 42 { flags: u32, inheritance: *const c_void });
info!(ImageBarrier = 45 {
    src_access: u32, dst_access: u32, old_layout: u32, new_layout: u32,
    src_family: u32, dst_family: u32, image: Handle, range: SubresourceRange
});
info!(SurfaceInfo = 1000009000 { flags: u32, module: Handle, window: Handle });
info!(SwapchainInfo = 1000001000 {
    flags: u32, surface: Handle, min_images: u32, format: u32, color_space: u32, extent: Extent,
    layers: u32, usage: u32, sharing: u32, family_count: u32, families: *const u32,
    transform: u32, alpha: u32, present_mode: u32, clipped: u32, old: Handle
});
info!(PresentInfo = 1000001001 {
    wait_count: u32, waits: *const Handle, chain_count: u32, chains: *const Handle,
    indices: *const u32, results: *mut ResultCode
});

type Resolver = unsafe extern "system" fn(Handle, *const c_char) -> Proc;
type Proc = Option<unsafe extern "system" fn()>;
type Allocator = *const c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(library: Handle, name: *const c_char) -> Proc;
    fn FreeLibrary(library: Handle) -> i32;
}

pub(super) struct Library(Handle);

impl Library {
    pub(super) fn open() -> io::Result<(Self, Resolver)> {
        let name: Vec<_> = "vulkan-1.dll\0".encode_utf16().collect();
        let handle = unsafe { LoadLibraryExW(name.as_ptr(), NULL, 0x800) }; // LOAD_LIBRARY_SEARCH_SYSTEM32
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let library = Self(handle);
        let resolve = unsafe { GetProcAddress(handle, c"vkGetInstanceProcAddr".as_ptr()) }
            .ok_or_else(io::Error::last_os_error)?;
        Ok((library, unsafe {
            mem::transmute::<unsafe extern "system" fn(), Resolver>(resolve)
        }))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

macro_rules! api {
    ($name:ident { $($field:ident = $symbol:literal ($($arg:ty),*) $(-> $ret:ty)?;)* }) => {
        pub(super) struct $name {
            $(pub(super) $field: unsafe extern "system" fn($($arg),*) $(-> $ret)?,)*
        }

        impl $name {
            pub(super) fn load(resolve: Resolver, context: Handle) -> Result<Self, &'static CStr> {
                Ok(Self {
                    $($field: unsafe {
                        let address = resolve(context, $symbol.as_ptr()).ok_or($symbol)?;
                        mem::transmute::<unsafe extern "system" fn(), unsafe extern "system" fn($($arg),*) $(-> $ret)?>(address)
                    },)*
                })
            }
        }
    };
}

api!(Global {
    create_instance = c"vkCreateInstance"(*const InstanceInfo, Allocator, *mut Handle) -> ResultCode;
});

api!(InstanceDestroy {
    destroy = c"vkDestroyInstance"(Handle, Allocator);
});

api!(Instance {
    create_surface = c"vkCreateWin32SurfaceKHR"(Handle, *const SurfaceInfo, Allocator, *mut Handle) -> ResultCode;
    destroy_surface = c"vkDestroySurfaceKHR"(Handle, Handle, Allocator);
    physical_devices = c"vkEnumeratePhysicalDevices"(Handle, *mut u32, *mut Handle) -> ResultCode;
    queue_properties = c"vkGetPhysicalDeviceQueueFamilyProperties"(Handle, *mut u32, *mut QueueProperties);
    surface_support = c"vkGetPhysicalDeviceSurfaceSupportKHR"(Handle, u32, Handle, *mut u32) -> ResultCode;
    capabilities = c"vkGetPhysicalDeviceSurfaceCapabilitiesKHR"(Handle, Handle, *mut SurfaceCapabilities) -> ResultCode;
    formats = c"vkGetPhysicalDeviceSurfaceFormatsKHR"(Handle, Handle, *mut u32, *mut SurfaceFormat) -> ResultCode;
    format_properties = c"vkGetPhysicalDeviceFormatProperties"(Handle, u32, *mut FormatProperties);
    image_properties = c"vkGetPhysicalDeviceImageFormatProperties"(Handle, u32, u32, u32, u32, u32, *mut ImageProperties) -> ResultCode;
    memory_properties = c"vkGetPhysicalDeviceMemoryProperties"(Handle, *mut MemoryProperties);
    create_device = c"vkCreateDevice"(Handle, *const DeviceInfo, Allocator, *mut Handle) -> ResultCode;
    device_proc = c"vkGetDeviceProcAddr"(Handle, *const c_char) -> Proc;
});

api!(DeviceDestroy {
    destroy = c"vkDestroyDevice"(Handle, Allocator);
});

api!(Device {
    wait_idle = c"vkDeviceWaitIdle"(Handle) -> ResultCode;
    queue = c"vkGetDeviceQueue"(Handle, u32, u32, *mut Handle);
    create_swapchain = c"vkCreateSwapchainKHR"(Handle, *const SwapchainInfo, Allocator, *mut Handle) -> ResultCode;
    destroy_swapchain = c"vkDestroySwapchainKHR"(Handle, Handle, Allocator);
    swapchain_images = c"vkGetSwapchainImagesKHR"(Handle, Handle, *mut u32, *mut Handle) -> ResultCode;
    acquire = c"vkAcquireNextImageKHR"(Handle, Handle, u64, Handle, Handle, *mut u32) -> ResultCode;
    present = c"vkQueuePresentKHR"(Handle, *const PresentInfo) -> ResultCode;
    submit = c"vkQueueSubmit"(Handle, u32, *const SubmitInfo, Handle) -> ResultCode;
    create_pool = c"vkCreateCommandPool"(Handle, *const CommandPoolInfo, Allocator, *mut Handle) -> ResultCode;
    reset_pool = c"vkResetCommandPool"(Handle, Handle, u32) -> ResultCode;
    destroy_pool = c"vkDestroyCommandPool"(Handle, Handle, Allocator);
    allocate_commands = c"vkAllocateCommandBuffers"(Handle, *const CommandAllocateInfo, *mut Handle) -> ResultCode;
    begin = c"vkBeginCommandBuffer"(Handle, *const CommandBeginInfo) -> ResultCode;
    end = c"vkEndCommandBuffer"(Handle) -> ResultCode;
    create_fence = c"vkCreateFence"(Handle, *const FenceInfo, Allocator, *mut Handle) -> ResultCode;
    destroy_fence = c"vkDestroyFence"(Handle, Handle, Allocator);
    wait_fences = c"vkWaitForFences"(Handle, u32, *const Handle, u32, u64) -> ResultCode;
    reset_fences = c"vkResetFences"(Handle, u32, *const Handle) -> ResultCode;
    create_buffer = c"vkCreateBuffer"(Handle, *const BufferInfo, Allocator, *mut Handle) -> ResultCode;
    destroy_buffer = c"vkDestroyBuffer"(Handle, Handle, Allocator);
    buffer_memory = c"vkGetBufferMemoryRequirements"(Handle, Handle, *mut MemoryRequirements);
    bind_buffer = c"vkBindBufferMemory"(Handle, Handle, Handle, u64) -> ResultCode;
    create_image = c"vkCreateImage"(Handle, *const ImageInfo, Allocator, *mut Handle) -> ResultCode;
    destroy_image = c"vkDestroyImage"(Handle, Handle, Allocator);
    image_memory = c"vkGetImageMemoryRequirements"(Handle, Handle, *mut MemoryRequirements);
    bind_image = c"vkBindImageMemory"(Handle, Handle, Handle, u64) -> ResultCode;
    allocate_memory = c"vkAllocateMemory"(Handle, *const MemoryInfo, Allocator, *mut Handle) -> ResultCode;
    free_memory = c"vkFreeMemory"(Handle, Handle, Allocator);
    map_memory = c"vkMapMemory"(Handle, Handle, u64, u64, u32, *mut Handle) -> ResultCode;
    unmap_memory = c"vkUnmapMemory"(Handle, Handle);
    barrier = c"vkCmdPipelineBarrier"(Handle, u32, u32, u32, u32, *const c_void, u32, *const c_void, u32, *const ImageBarrier);
    copy = c"vkCmdCopyBufferToImage"(Handle, Handle, Handle, u32, u32, *const BufferImageCopy);
    blit = c"vkCmdBlitImage"(Handle, Handle, u32, Handle, u32, u32, *const ImageBlit, u32);
});
