//! A Win32 Vulkan renderer for 2D UI scenes in client-area pixels.

mod raster;
mod vulkan;

use crate::windows_call;
use std::ffi::{CStr, c_void};
use std::{fmt, io, ptr, slice};
use vulkan as vk;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const TRANSPARENT: Self = Self {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 0,
    };

    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 255,
        }
    }

    pub(crate) fn with_opacity(self, opacity: f32) -> Self {
        Self {
            alpha: (f32::from(self.alpha) * opacity.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub(crate) fn is_visible(self) -> bool {
        [
            self.x,
            self.y,
            self.width,
            self.height,
            self.x + self.width,
            self.y + self.height,
        ]
        .into_iter()
        .all(f32::is_finite)
            && self.width > 0.0
            && self.height > 0.0
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        self.is_visible()
            && x >= self.x
            && y >= self.y
            && x < self.x + self.width
            && y < self.y + self.height
    }
}

#[derive(Clone, Debug)]
pub struct Text {
    pub content: String,
    pub color: Color,
    pub size: f32,
    pub family: String,
}

impl Text {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            color: Color::WHITE,
            size: 16.0,
            family: "Segoe UI".into(),
        }
    }
}

#[derive(Clone, Debug)]
enum Draw {
    Rect {
        bounds: Rect,
        radius: f32,
        color: Color,
    },
    Text {
        bounds: Rect,
        text: Text,
        caret: Option<usize>,
    },
}

#[derive(Clone, Debug)]
pub struct Scene {
    /// Opaque clear color for the window. The alpha channel is ignored.
    pub background: Color,
    draws: Vec<Draw>,
}

impl Scene {
    pub fn new(background: Color) -> Self {
        Self {
            background,
            draws: Vec::new(),
        }
    }

    pub fn rect(&mut self, bounds: Rect, radius: f32, color: Color) {
        self.draws.push(Draw::Rect {
            bounds,
            radius,
            color,
        });
    }

    pub fn text(&mut self, bounds: Rect, text: Text) {
        self.text_with_caret(bounds, text, None);
    }

    pub(crate) fn text_with_caret(&mut self, bounds: Rect, text: Text, caret: Option<usize>) {
        self.draws.push(Draw::Text {
            bounds,
            text,
            caret,
        });
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RendererOptions {
    /// Enable 2× supersampling when Vulkan can resolve it, or smooth shape edges at native resolution.
    pub antialias: bool,
}

impl Default for RendererOptions {
    fn default() -> Self {
        Self { antialias: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStatus {
    Presented,
    Skipped,
}

#[derive(Debug)]
pub enum RenderError {
    Loader(io::Error),
    MissingFunction(&'static CStr),
    NoDevice,
    UnsupportedSurface,
    FrameTooLarge,
    Vulkan { operation: &'static str, code: i32 },
    Windows(io::Error),
}

impl fmt::Display for RenderError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loader(error) => write!(out, "could not load Vulkan: {error}"),
            Self::MissingFunction(name) => write!(
                out,
                "Vulkan function unavailable: {}",
                name.to_string_lossy()
            ),
            Self::NoDevice => out.write_str("no Vulkan graphics device can present to this window"),
            Self::UnsupportedSurface => {
                out.write_str("the Vulkan surface cannot display RGBA frames")
            }
            Self::FrameTooLarge => out.write_str("UI frame exceeds the renderer's size limit"),
            Self::Vulkan { operation, code } => {
                write!(out, "{operation} failed with VkResult {code}")
            }
            Self::Windows(error) => error.fmt(out),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Loader(error) | Self::Windows(error) => Some(error),
            _ => None,
        }
    }
}

/// Presents a 2D scene to an existing Win32 window using a FIFO Vulkan swapchain.
///
/// Shapes and text are rasterized into a staging buffer. Where the Vulkan
/// device supports it, a linear image blit resolves the 2× supersampled frame.
pub struct Renderer {
    window: vk::Handle,
    device: Device,
    target: Target,
    options: RendererOptions,
}

impl Renderer {
    /// Creates a renderer for a window on the current thread.
    ///
    /// # Safety
    ///
    /// `window` must be a live Win32 HWND that outlives the renderer. The caller
    /// must keep window and renderer operations on the window's owning thread.
    pub unsafe fn new(window: *mut c_void, options: RendererOptions) -> Result<Self, RenderError> {
        let instance = Instance::new(window)?;
        Ok(Self {
            window,
            device: Device::new(instance)?,
            target: Target::default(),
            options,
        })
    }

    pub fn client_size(&self) -> Result<(u32, u32), RenderError> {
        windows_call::client_size(self.window).map_err(RenderError::Windows)
    }

    /// Presents one frame. Call again after `Skipped` if the window becomes drawable.
    /// The call waits for GPU work on the window thread before queueing presentation.
    pub fn render(&mut self, scene: &Scene) -> Result<FrameStatus, RenderError> {
        let size = self.client_size()?;
        if size.0 == 0 || size.1 == 0 {
            return Ok(FrameStatus::Skipped);
        }
        if self.target.requested != size {
            self.reset_target();
            match self.target.create(&self.device, size, self.options) {
                Err(RenderError::Vulkan {
                    code: vk::OUT_OF_DATE,
                    ..
                }) => {
                    self.reset_target();
                    return Ok(FrameStatus::Skipped);
                }
                Err(error) => {
                    self.reset_target();
                    return Err(error);
                }
                Ok(()) => {}
            }
        }

        let pixels =
            unsafe { slice::from_raw_parts_mut(self.target.mapped.cast(), self.target.byte_len) };
        raster::paint(
            pixels,
            self.target.source,
            self.target.scale,
            self.target.format,
            self.options.antialias,
            scene,
        )
        .map_err(RenderError::Windows)?;

        let result = self.device.present(&self.target);
        match result {
            Ok(suboptimal) => {
                if suboptimal {
                    self.reset_target();
                }
                Ok(FrameStatus::Presented)
            }
            Err(RenderError::Vulkan {
                code: vk::TIMEOUT | vk::NOT_READY,
                ..
            }) => Ok(FrameStatus::Skipped),
            Err(RenderError::Vulkan {
                code: vk::OUT_OF_DATE,
                ..
            }) => {
                self.reset_target();
                Ok(FrameStatus::Skipped)
            }
            Err(error) => {
                self.reset_target();
                Err(error)
            }
        }
    }

    fn reset_target(&mut self) {
        self.target.destroy(&self.device);
        self.target = Target::default();
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.reset_target();
    }
}

struct Instance {
    _library: vk::Library,
    api: vk::Instance,
    destroy: vk::InstanceDestroy,
    handle: vk::Handle,
    surface: vk::Handle,
}

impl Instance {
    fn new(window: vk::Handle) -> Result<Self, RenderError> {
        let module = windows_call::window_instance(window).map_err(RenderError::Windows)?;
        let (library, resolve) = vk::Library::open().map_err(RenderError::Loader)?;
        let global = vk::Global::load(resolve, vk::NULL).map_err(RenderError::MissingFunction)?;
        let extensions = [c"VK_KHR_surface".as_ptr(), c"VK_KHR_win32_surface".as_ptr()];
        let info = vk::InstanceInfo {
            extensions: extensions.len() as u32,
            extension_names: extensions.as_ptr(),
            ..vk::InstanceInfo::new()
        };
        let mut handle = vk::NULL;
        check("vkCreateInstance", unsafe {
            (global.create_instance)(&info, ptr::null(), &mut handle)
        })?;
        let destroy =
            vk::InstanceDestroy::load(resolve, handle).map_err(RenderError::MissingFunction)?;
        let api = vk::Instance::load(resolve, handle).map_err(|function| {
            unsafe { (destroy.destroy)(handle, ptr::null()) };
            RenderError::MissingFunction(function)
        })?;
        let mut instance = Self {
            _library: library,
            api,
            destroy,
            handle,
            surface: vk::NULL,
        };
        let surface = vk::SurfaceInfo {
            window,
            module,
            ..vk::SurfaceInfo::new()
        };
        check("vkCreateWin32SurfaceKHR", unsafe {
            (instance.api.create_surface)(handle, &surface, ptr::null(), &mut instance.surface)
        })?;
        Ok(instance)
    }

    fn select_device(&self) -> Result<(vk::Handle, u32, vk::Handle), RenderError> {
        let adapters = enumerate("vkEnumeratePhysicalDevices", |count, out| unsafe {
            (self.api.physical_devices)(self.handle, count, out)
        })?;
        for physical in adapters {
            let mut count = 0;
            unsafe { (self.api.queue_properties)(physical, &mut count, ptr::null_mut()) };
            let mut families = vec![vk::QueueProperties::default(); count as usize];
            unsafe { (self.api.queue_properties)(physical, &mut count, families.as_mut_ptr()) };

            for (index, family) in families.iter().take(count as usize).enumerate() {
                // Graphics queues support all transfer commands used by this renderer.
                if family.count == 0 || family.flags & 1 == 0 {
                    continue;
                }
                let index = index as u32;
                let mut supported = 0;
                check("vkGetPhysicalDeviceSurfaceSupportKHR", unsafe {
                    (self.api.surface_support)(physical, index, self.surface, &mut supported)
                })?;
                if supported == 0 {
                    continue;
                }
                let mut caps = vk::SurfaceCapabilities::default();
                check("vkGetPhysicalDeviceSurfaceCapabilitiesKHR", unsafe {
                    (self.api.capabilities)(physical, self.surface, &mut caps)
                })?;
                if caps.usage & vk::USAGE_TRANSFER_DST == 0 {
                    continue;
                }

                let queue = vk::QueueInfo {
                    family: index,
                    count: 1,
                    priorities: &1.0,
                    ..vk::QueueInfo::new()
                };
                let extension = c"VK_KHR_swapchain".as_ptr();
                let info = vk::DeviceInfo {
                    queue_count: 1,
                    queues: &queue,
                    extensions: 1,
                    extension_names: &extension,
                    ..vk::DeviceInfo::new()
                };
                let mut device = vk::NULL;
                let code =
                    unsafe { (self.api.create_device)(physical, &info, ptr::null(), &mut device) };
                if code == -7 {
                    break;
                } // VK_ERROR_EXTENSION_NOT_PRESENT
                check("vkCreateDevice", code)?;
                return Ok((physical, index, device));
            }
        }
        Err(RenderError::NoDevice)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            if !self.surface.is_null() {
                (self.api.destroy_surface)(self.handle, self.surface, ptr::null());
            }
            (self.destroy.destroy)(self.handle, ptr::null());
        }
    }
}

struct Device {
    instance: Instance,
    api: vk::Device,
    destroy: vk::DeviceDestroy,
    physical: vk::Handle,
    handle: vk::Handle,
    queue: vk::Handle,
    pool: vk::Handle,
    command: vk::Handle,
    fence: vk::Handle,
    memory: vk::MemoryProperties,
}

impl Device {
    fn new(instance: Instance) -> Result<Self, RenderError> {
        let (physical, family, handle) = instance.select_device()?;
        let resolve = instance.api.device_proc;
        let destroy =
            vk::DeviceDestroy::load(resolve, handle).map_err(RenderError::MissingFunction)?;
        let api = vk::Device::load(resolve, handle).map_err(|function| {
            unsafe { (destroy.destroy)(handle, ptr::null()) };
            RenderError::MissingFunction(function)
        })?;
        let mut device = Self {
            instance,
            api,
            destroy,
            physical,
            handle,
            queue: vk::NULL,
            pool: vk::NULL,
            command: vk::NULL,
            fence: vk::NULL,
            memory: vk::MemoryProperties::default(),
        };
        unsafe {
            (device.api.queue)(handle, family, 0, &mut device.queue);
            (device.instance.api.memory_properties)(physical, &mut device.memory);
        }
        let pool = vk::CommandPoolInfo {
            family,
            ..vk::CommandPoolInfo::new()
        };
        check("vkCreateCommandPool", unsafe {
            (device.api.create_pool)(handle, &pool, ptr::null(), &mut device.pool)
        })?;
        let command = vk::CommandAllocateInfo {
            pool: device.pool,
            count: 1,
            ..vk::CommandAllocateInfo::new()
        };
        check("vkAllocateCommandBuffers", unsafe {
            (device.api.allocate_commands)(handle, &command, &mut device.command)
        })?;
        check("vkCreateFence", unsafe {
            (device.api.create_fence)(
                handle,
                &vk::FenceInfo::new(),
                ptr::null(),
                &mut device.fence,
            )
        })?;
        Ok(device)
    }

    fn allocate(
        &self,
        requirements: vk::MemoryRequirements,
        flags: u32,
    ) -> Result<vk::Handle, RenderError> {
        let memory_type = self
            .memory
            .types
            .iter()
            .take(self.memory.type_count as usize)
            .enumerate()
            .find(|(index, memory)| {
                requirements.type_bits & (1 << index) != 0 && memory.flags & flags == flags
            })
            .map(|(index, _)| index as u32)
            .ok_or(RenderError::UnsupportedSurface)?;
        let info = vk::MemoryInfo {
            size: requirements.size,
            memory_type,
            ..vk::MemoryInfo::new()
        };
        let mut memory = vk::NULL;
        check("vkAllocateMemory", unsafe {
            (self.api.allocate_memory)(self.handle, &info, ptr::null(), &mut memory)
        })?;
        Ok(memory)
    }

    fn wait_fence(&self) -> Result<(), RenderError> {
        check("vkWaitForFences", unsafe {
            (self.api.wait_fences)(self.handle, 1, &self.fence, 1, u64::MAX)
        })?;
        check("vkResetFences", unsafe {
            (self.api.reset_fences)(self.handle, 1, &self.fence)
        })
    }

    fn present(&self, target: &Target) -> Result<bool, RenderError> {
        let mut index = 0;
        let acquired = unsafe {
            (self.api.acquire)(
                self.handle,
                target.swapchain,
                50_000_000,
                vk::NULL,
                self.fence,
                &mut index,
            )
        };
        if acquired != vk::SUBOPTIMAL {
            check("vkAcquireNextImageKHR", acquired)?;
        }
        self.wait_fence()?;
        check("vkResetCommandPool", unsafe {
            (self.api.reset_pool)(self.handle, self.pool, 0)
        })?;
        let begin = vk::CommandBeginInfo {
            flags: 1,
            ..vk::CommandBeginInfo::new()
        }; // ONE_TIME_SUBMIT
        check("vkBeginCommandBuffer", unsafe {
            (self.api.begin)(self.command, &begin)
        })?;
        let destination = target.images[index as usize];
        let source = if target.scale == 1 {
            destination
        } else {
            target.offscreen
        };
        self.transition(source, Transfer::Discard);
        let copy = vk::BufferImageCopy {
            subresource: layers(),
            extent: extent3(target.source),
            ..vk::BufferImageCopy::default()
        };
        unsafe {
            (self.api.copy)(
                self.command,
                target.buffer,
                source,
                vk::LAYOUT_TRANSFER_DST,
                1,
                &copy,
            )
        };
        if target.scale != 1 {
            self.transition(source, Transfer::Read);
            self.transition(destination, Transfer::Discard);
            let blit = vk::ImageBlit {
                source: layers(),
                source_offsets: offsets(target.source),
                destination: layers(),
                destination_offsets: offsets(target.extent),
            };
            unsafe {
                (self.api.blit)(
                    self.command,
                    source,
                    vk::LAYOUT_TRANSFER_SRC,
                    destination,
                    vk::LAYOUT_TRANSFER_DST,
                    1,
                    &blit,
                    1,
                )
            };
        }
        self.transition(destination, Transfer::Present);
        check("vkEndCommandBuffer", unsafe {
            (self.api.end)(self.command)
        })?;

        let submit = vk::SubmitInfo {
            command_count: 1,
            commands: &self.command,
            ..vk::SubmitInfo::new()
        };
        check("vkQueueSubmit", unsafe {
            (self.api.submit)(self.queue, 1, &submit, self.fence)
        })?;
        // Waiting on the host also makes it safe to reuse the mapped upload buffer next frame.
        self.wait_fence()?;
        let present = vk::PresentInfo {
            chain_count: 1,
            chains: &target.swapchain,
            indices: &index,
            ..vk::PresentInfo::new()
        };
        let code = unsafe { (self.api.present)(self.queue, &present) };
        if code != vk::SUBOPTIMAL {
            check("vkQueuePresentKHR", code)?;
        }
        Ok(acquired == vk::SUBOPTIMAL || code == vk::SUBOPTIMAL)
    }

    fn transition(&self, image: vk::Handle, transition: Transfer) {
        let (old, new, from, to, src_access, dst_access) = match transition {
            Transfer::Discard => (
                vk::LAYOUT_UNDEFINED,
                vk::LAYOUT_TRANSFER_DST,
                vk::STAGE_TOP,
                vk::STAGE_TRANSFER,
                0,
                vk::ACCESS_TRANSFER_WRITE,
            ),
            Transfer::Read => (
                vk::LAYOUT_TRANSFER_DST,
                vk::LAYOUT_TRANSFER_SRC,
                vk::STAGE_TRANSFER,
                vk::STAGE_TRANSFER,
                vk::ACCESS_TRANSFER_WRITE,
                vk::ACCESS_TRANSFER_READ,
            ),
            Transfer::Present => (
                vk::LAYOUT_TRANSFER_DST,
                vk::LAYOUT_PRESENT,
                vk::STAGE_TRANSFER,
                vk::STAGE_BOTTOM,
                vk::ACCESS_TRANSFER_WRITE,
                0,
            ),
        };
        let barrier = vk::ImageBarrier {
            src_access,
            dst_access,
            old_layout: old,
            new_layout: new,
            src_family: u32::MAX,
            dst_family: u32::MAX,
            image,
            range: vk::SubresourceRange {
                aspect: vk::COLOR_ASPECT,
                levels: 1,
                layers: 1,
                ..vk::SubresourceRange::default()
            },
            ..vk::ImageBarrier::new()
        };
        unsafe {
            (self.api.barrier)(
                self.command,
                from,
                to,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                1,
                &barrier,
            )
        };
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            (self.api.wait_idle)(self.handle);
            if !self.fence.is_null() {
                (self.api.destroy_fence)(self.handle, self.fence, ptr::null());
            }
            if !self.pool.is_null() {
                (self.api.destroy_pool)(self.handle, self.pool, ptr::null());
            }
            (self.destroy.destroy)(self.handle, ptr::null());
        }
    }
}

enum Transfer {
    Discard,
    Read,
    Present,
}

#[derive(Default)]
struct Target {
    requested: (u32, u32),
    extent: vk::Extent,
    source: vk::Extent,
    format: u32,
    scale: u32,
    byte_len: usize,
    swapchain: vk::Handle,
    images: Vec<vk::Handle>,
    offscreen: vk::Handle,
    offscreen_memory: vk::Handle,
    buffer: vk::Handle,
    buffer_memory: vk::Handle,
    mapped: vk::Handle,
}

impl Target {
    fn create(
        &mut self,
        device: &Device,
        size: (u32, u32),
        options: RendererOptions,
    ) -> Result<(), RenderError> {
        let instance = &device.instance;
        let mut caps = vk::SurfaceCapabilities::default();
        check("vkGetPhysicalDeviceSurfaceCapabilitiesKHR", unsafe {
            (instance.api.capabilities)(device.physical, instance.surface, &mut caps)
        })?;
        if caps.usage & vk::USAGE_TRANSFER_DST == 0 || caps.composite_alpha == 0 {
            return Err(RenderError::UnsupportedSurface);
        }
        self.extent = if caps.current_extent.width == u32::MAX {
            vk::Extent {
                width: size.0.clamp(caps.min_extent.width, caps.max_extent.width),
                height: size.1.clamp(caps.min_extent.height, caps.max_extent.height),
            }
        } else {
            caps.current_extent
        };
        if self.extent.width == 0 || self.extent.height == 0 {
            return Err(RenderError::Vulkan {
                operation: "surface extent",
                code: vk::OUT_OF_DATE,
            });
        }
        let formats = enumerate(
            "vkGetPhysicalDeviceSurfaceFormatsKHR",
            |count, out| unsafe {
                (instance.api.formats)(device.physical, instance.surface, count, out)
            },
        )?;
        let format = vk::DESIRED_FORMATS
            .iter()
            .find_map(|&candidate| {
                formats
                    .iter()
                    .find(|f| (f.format == candidate || f.format == 0) && f.color_space == 0)
                    .map(|f| vk::SurfaceFormat {
                        format: candidate,
                        color_space: f.color_space,
                    })
            })
            .ok_or(RenderError::UnsupportedSurface)?;
        self.format = format.format;
        self.source = self.extent;
        self.scale = 1;
        if options.antialias && can_supersample(device, self.format, self.extent) {
            self.scale = 2;
            self.source.width *= 2;
            self.source.height *= 2;
        }
        self.byte_len = frame_bytes(self.source).ok_or(RenderError::FrameTooLarge)?;

        let desired_images = caps.min_images.saturating_add(1);
        let image_count = if caps.max_images == 0 {
            desired_images
        } else {
            desired_images.min(caps.max_images)
        };
        let swapchain = vk::SwapchainInfo {
            surface: instance.surface,
            min_images: image_count,
            format: self.format,
            color_space: format.color_space,
            extent: self.extent,
            layers: 1,
            usage: vk::USAGE_TRANSFER_DST,
            transform: caps.current_transform,
            alpha: 1 << caps.composite_alpha.trailing_zeros(),
            present_mode: 2, // VK_PRESENT_MODE_FIFO_KHR (vsync)
            clipped: 1,
            ..vk::SwapchainInfo::new()
        };
        let api = &device.api;
        let handle = device.handle;
        check("vkCreateSwapchainKHR", unsafe {
            (api.create_swapchain)(handle, &swapchain, ptr::null(), &mut self.swapchain)
        })?;
        self.images = enumerate("vkGetSwapchainImagesKHR", |count, out| unsafe {
            (api.swapchain_images)(handle, self.swapchain, count, out)
        })?;

        let buffer = vk::BufferInfo {
            size: self.byte_len as u64,
            usage: vk::USAGE_TRANSFER_SRC,
            ..vk::BufferInfo::new()
        };
        check("vkCreateBuffer", unsafe {
            (api.create_buffer)(handle, &buffer, ptr::null(), &mut self.buffer)
        })?;
        let mut requirements = vk::MemoryRequirements::default();
        unsafe { (api.buffer_memory)(handle, self.buffer, &mut requirements) };
        self.buffer_memory = device.allocate(requirements, 0x2 | 0x4)?; // HOST_VISIBLE | HOST_COHERENT
        check("vkBindBufferMemory", unsafe {
            (api.bind_buffer)(handle, self.buffer, self.buffer_memory, 0)
        })?;
        check("vkMapMemory", unsafe {
            (api.map_memory)(
                handle,
                self.buffer_memory,
                0,
                self.byte_len as u64,
                0,
                &mut self.mapped,
            )
        })?;
        if self.scale != 1 {
            self.create_offscreen(device)?;
        }
        self.requested = size;
        Ok(())
    }

    fn create_offscreen(&mut self, device: &Device) -> Result<(), RenderError> {
        let api = &device.api;
        let handle = device.handle;
        let image = vk::ImageInfo {
            image_type: 1,
            format: self.format,
            extent: extent3(self.source),
            levels: 1,
            layers: 1,
            samples: 1,
            usage: vk::USAGE_TRANSFER_SRC | vk::USAGE_TRANSFER_DST,
            ..vk::ImageInfo::new()
        };
        check("vkCreateImage", unsafe {
            (api.create_image)(handle, &image, ptr::null(), &mut self.offscreen)
        })?;
        let mut requirements = vk::MemoryRequirements::default();
        unsafe { (api.image_memory)(handle, self.offscreen, &mut requirements) };
        self.offscreen_memory = device.allocate(requirements, 0)?;
        check("vkBindImageMemory", unsafe {
            (api.bind_image)(handle, self.offscreen, self.offscreen_memory, 0)
        })
    }

    fn destroy(&mut self, device: &Device) {
        if self.swapchain.is_null() {
            return;
        }
        let api = &device.api;
        let handle = device.handle;
        unsafe {
            (api.wait_idle)(handle);
            if !self.mapped.is_null() {
                (api.unmap_memory)(handle, self.buffer_memory);
            }
            if !self.buffer.is_null() {
                (api.destroy_buffer)(handle, self.buffer, ptr::null());
            }
            if !self.buffer_memory.is_null() {
                (api.free_memory)(handle, self.buffer_memory, ptr::null());
            }
            if !self.offscreen.is_null() {
                (api.destroy_image)(handle, self.offscreen, ptr::null());
            }
            if !self.offscreen_memory.is_null() {
                (api.free_memory)(handle, self.offscreen_memory, ptr::null());
            }
            (api.destroy_swapchain)(handle, self.swapchain, ptr::null());
        }
    }
}

fn can_supersample(device: &Device, format: u32, extent: vk::Extent) -> bool {
    let source = vk::Extent {
        width: extent.width.saturating_mul(2),
        height: extent.height.saturating_mul(2),
    };
    if frame_bytes(source).is_none() {
        return false;
    }
    let api = &device.instance.api;
    let mut features = vk::FormatProperties::default();
    unsafe { (api.format_properties)(device.physical, format, &mut features) };
    if features.optimal & vk::BLIT_LINEAR_FEATURES != vk::BLIT_LINEAR_FEATURES {
        return false;
    }
    let mut properties = vk::ImageProperties::default();
    let code = unsafe {
        (api.image_properties)(
            device.physical,
            format,
            1,
            0,
            vk::USAGE_TRANSFER_SRC | vk::USAGE_TRANSFER_DST,
            0,
            &mut properties,
        )
    };
    code == vk::SUCCESS
        && source.width <= properties.max_extent.width
        && source.height <= properties.max_extent.height
}

fn frame_bytes(extent: vk::Extent) -> Option<usize> {
    // Keep staging memory bounded even for unusual monitor arrangements.
    let bytes = u64::from(extent.width) * u64::from(extent.height);
    (bytes <= 64 * 1024 * 1024).then(|| bytes as usize * 4)
}

fn layers() -> vk::SubresourceLayers {
    vk::SubresourceLayers {
        aspect: vk::COLOR_ASPECT,
        layers: 1,
        ..vk::SubresourceLayers::default()
    }
}

fn offsets(size: vk::Extent) -> [vk::Offset3; 2] {
    [
        vk::Offset3::default(),
        vk::Offset3 {
            x: size.width as i32,
            y: size.height as i32,
            z: 1,
        },
    ]
}

fn extent3(size: vk::Extent) -> vk::Extent3 {
    vk::Extent3 {
        width: size.width,
        height: size.height,
        depth: 1,
    }
}

fn check(operation: &'static str, code: vk::ResultCode) -> Result<(), RenderError> {
    if code == vk::SUCCESS {
        Ok(())
    } else {
        Err(RenderError::Vulkan { operation, code })
    }
}

fn enumerate<T: Default + Clone>(
    operation: &'static str,
    mut query: impl FnMut(*mut u32, *mut T) -> vk::ResultCode,
) -> Result<Vec<T>, RenderError> {
    loop {
        let mut count = 0;
        check(operation, query(&mut count, ptr::null_mut()))?;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut values = vec![T::default(); count as usize];
        let result = query(&mut count, values.as_mut_ptr());
        if result == vk::INCOMPLETE {
            continue;
        }
        check(operation, result)?;
        values.truncate(count as usize);
        return Ok(values);
    }
}
