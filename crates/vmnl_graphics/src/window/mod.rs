// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

mod api;
mod builder;
mod event;
mod inner;
mod input;
mod monitors;
mod render;
mod render_target;
mod render_target_info;
mod runtime;
mod shaders;
mod surface_color;
use std::sync::Arc;

use crate::window::inner::VMNLWindow;
use crate::{Context, VMNLResult};
pub use api::{FrameRenderer, RenderMode};
pub(crate) use builder::{validate_size_limits, validate_window_size, WindowOptions};
pub use builder::{PresentMode, WindowBuilder};
pub use event::{Event, EventKind};
pub(crate) use input::CursorImage;
pub use input::{
    Cursor, CursorBuilder, CursorMode, GamepadAxis, GamepadButton, GamepadState, Input,
    JoystickButtonState, JoystickHatState, JoystickId, JoystickSample, JoystickState,
    JoystickStatus, Key, KeyboardState, Modifiers, MouseButton, MouseState, Scancode,
    StandardCursor, StandardCursorBuilder, StickAngleConvention, StickConfig, StickState,
};
pub use monitors::{MonitorInfo, Monitors, VideoMode};
pub use render_target::{DepthFormat, RenderTargetConfig};
pub use render_target_info::{ColorFormat, RenderTargetInfo};
pub use shaders::VertexShaderInterface;
pub use surface_color::{
    SurfaceColorConfig, SurfaceColorFallback, SurfaceColorInfo, SurfaceColorPair,
    SurfaceColorSelection, SurfaceColorSpace,
};
use vulkano::{
    device::Device, memory::allocator::StandardMemoryAllocator, render_pass::RenderPass,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    /// Current size of the window used for scaling and coordinate transformations in shaders.
    window_size: [f32; 2],
}

/// Managed 48-byte push block for the transform vertex interface (std430):
/// `viewport` at offset 0 stores `[w, h, 0, 0]`, `row_x` at offset 16 and `row_y` at offset 32
/// store `[a, b, t, 0]` / `[c, d, t, 0]`. The viewport comes first so a legacy fragment
/// shader reading `vec2 window_size` at offset 0 keeps working with a managed vertex shader.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TransformPushConstants {
    /// Active viewport extent `[w, h, 0, 0]` used to map pixels to NDC.
    viewport: [f32; 4],
    /// Affine row `[a, b, tx, 0]` mapping local X and adding the pixel translation.
    row_x: [f32; 4],
    /// Affine row `[c, d, ty, 0]` mapping local Y and adding the pixel translation.
    row_y: [f32; 4],
}

impl TransformPushConstants {
    /// Builds the push block for an effective transform and a framebuffer extent.
    ///
    /// The pass mapping is the identity in framebuffer coordinates when no camera is active,
    /// so the item transform rows are used directly.
    fn new(transform: crate::d2::Transform2D, extent: [f32; 2]) -> Self {
        let rows = transform.affine_rows();
        Self {
            viewport: [extent[0], extent[1], 0.0, 0.0],
            row_x: [rows[0][0], rows[0][1], rows[0][2], 0.0],
            row_y: [rows[1][0], rows[1][1], rows[1][2], 0.0],
        }
    }
}

/// The `Window` struct represents an application window in the VMNL library, providing methods for managing window properties, handling events, and coordinating rendering.
///
/// It serves as the primary interface for interacting with the windowing system and encapsulates the underlying implementation details.
pub struct Window {
    /// The internal implementation of the window, which manages the actual GLFW window and related state.
    pub(in crate::window) inner: VMNLWindow,
}

impl Window {
    /// Creates a new `Window` instance with default configuration options.
    ///
    /// Returns a `VMNLResult` containing the newly created `Window` instance or an error if the window creation fails.
    ///
    /// # Arguments
    ///
    /// - `context`: The graphics context to associate with the window.
    ///
    /// # Errors
    ///
    /// Propagates the same initialization errors as [`WindowBuilder::build`].
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, Window};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let window = Window::new(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(context: &Context) -> VMNLResult<Self> {
        Self::builder().build(context)
    }

    /// Provides a builder for constructing a `Window` instance with customizable options.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, Window};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let window = Window::builder()
    ///     .title("VMNL")
    ///     .size(800, 600)
    ///     .build(&context)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn builder() -> WindowBuilder {
        WindowBuilder::default()
    }

    /// Internal method to create a `Window` instance from the provided `WindowOptions`.
    pub(crate) fn from_options(context: &Context, options: &WindowOptions) -> VMNLResult<Self> {
        options.render_target.validate()?;
        validate_window_size(options.width, options.height)?;
        validate_size_limits(
            options.min_width,
            options.min_height,
            options.max_width,
            options.max_height,
        )?;
        let mut inner_window: VMNLWindow = VMNLWindow::create(context, options)?;

        if options.configure_window_polling {
            inner_window.configure_window_polling();
        }
        inner_window.set_size_limits(
            options.min_width,
            options.min_height,
            options.max_width,
            options.max_height,
        )?;
        inner_window.set_clear_color(options.clear_color);
        Ok(Self {
            inner: inner_window,
        })
    }

    /// Returns the immutable attachment configuration validated at window construction.
    ///
    /// The returned copy performs no allocation, synchronization or GPU query. Depth
    /// format and clear value persist across resize; image extent follows the swapchain.
    /// This does not expose backend image handles or imply that depth testing is enabled.
    ///
    /// # Example
    ///
    /// See [`render_target_config` in the shared example](Self#example-window-render-target).
    #[must_use]
    pub const fn render_target_config(&self) -> RenderTargetConfig {
        self.inner.config.render_target
    }

    /// Returns resolved attachment properties, copied from the created render pass.
    ///
    /// Color format includes the surface fallback selected at build; samples and
    /// depth format describe actual attachments. Resize preserves this description.
    /// This allocates nothing and performs no GPU query or synchronization. Equal
    /// descriptions do not make pipelines shareable across windows; use
    /// [`crate::raw::Pipeline::validate_target`] for that check.
    ///
    /// # Example
    ///
    /// <a id="example-window-render-target"></a>
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, Window};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let window = Window::new(&context)?;
    /// let config = window.render_target_config();
    /// let info = window.render_target_info();
    /// assert_eq!(info.depth_format(), config.depth_value());
    /// assert_eq!(info.sample_count(), 1);
    /// println!("Actual swapchain color format {}", info.color_format());
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub const fn render_target_info(&self) -> RenderTargetInfo {
        self.inner.config.render_target_info
    }

    /// Borrows the surface color request and resolved pair captured at window creation.
    ///
    /// Normal swapchain recreation preserves this pair. This borrows the snapshot without
    /// allocating, querying the surface or synchronizing with the GPU.
    ///
    /// <a id="example-window-surface-color"></a>
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{ColorFormat, Context, SurfaceColorConfig, SurfaceColorSelection,
    ///     SurfaceColorSpace, Window};
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let window = Window::builder()
    ///     .surface_color(SurfaceColorConfig::exact(
    ///         ColorFormat::B8G8R8A8_SRGB, SurfaceColorSpace::SRGB_NON_LINEAR,
    ///     ))
    ///     .build(&context)?;
    /// let info = window.surface_color_info();
    /// assert_eq!(info.pair().format(), ColorFormat::B8G8R8A8_SRGB);
    /// assert_eq!(info.requested().exact_pair(), Some(info.pair()));
    /// assert_eq!(info.selection(), SurfaceColorSelection::Exact);
    /// assert!(!info.used_fallback());
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub const fn surface_color_info(&self) -> &SurfaceColorInfo {
        &self.inner.config.surface_color_info
    }

    /// Queries the current format and color-space pairs on this window's surface.
    ///
    /// Call on the window thread. This performs a native query and allocates a vector, preserving
    /// every pair in report order, including pairs that VMNL cannot select. Use
    /// [`Self::is_surface_color_pair_selectable`] to check a candidate.
    ///
    /// # Errors
    ///
    /// Returns `VulkanSurfaceColorQueryFailed` if the format query fails, or `VulkanSurfaceLost`
    /// or `VulkanOutOfMemory` when reported by Vulkan.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # fn inspect(window: &vmnl_graphics::Window) -> vmnl_graphics::VMNLResult<()> {
    /// for pair in window.surface_color_pairs()? {
    ///     println!("{} / {}", pair.format(), pair.color_space());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn surface_color_pairs(&self) -> VMNLResult<Vec<SurfaceColorPair>> {
        self.inner.surface_color_pairs()
    }

    /// Checks whether a reported pair meets this window's surface color selection requirements.
    ///
    /// Call on the window thread. This can query and allocate a fresh surface inventory and
    /// query format properties. A selectable pair must be known to the backend, use an enabled
    /// color space and support the window's alpha-blended 2D pipeline. A new window revalidates
    /// the pair on its own surface. Resource creation can still fail and this check does not
    /// qualify a color conversion or HDR workflow.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::surface_color_pairs`] errors and returns `VulkanValidationFailed`
    /// if the backend rejects the format properties query.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # fn inspect(window: &vmnl_graphics::Window) -> vmnl_graphics::VMNLResult<()> {
    /// # use vmnl_graphics::{ColorFormat, SurfaceColorPair, SurfaceColorSpace};
    /// let pair = SurfaceColorPair::new(ColorFormat::B8G8R8A8_UNORM, SurfaceColorSpace::SRGB_NON_LINEAR);
    /// let selectable = window.is_surface_color_pair_selectable(pair)?;
    /// println!("{selectable}");
    /// # Ok(())
    /// # }
    /// ```
    pub fn is_surface_color_pair_selectable(&self, pair: SurfaceColorPair) -> VMNLResult<bool> {
        self.inner.is_surface_color_pair_selectable(pair)
    }

    pub(crate) fn device(&self) -> Arc<Device> {
        self.inner.handle.vmnl_instance.device.clone()
    }

    pub(crate) fn raw_color_blend_defaults(&self) -> crate::common::ColorBlendOverrides {
        self.inner.handle.vmnl_instance.raw_color_blend_defaults
    }

    pub(crate) fn memory_allocator(&self) -> Arc<StandardMemoryAllocator> {
        self.inner.handle.vmnl_instance.memory_allocator.clone()
    }

    /// Clones the context for constructing resources bound to this window.
    pub(crate) fn resource_context(&self) -> Context {
        Context {
            inner: self.inner.handle.vmnl_instance.clone(),
        }
    }

    pub(crate) fn render_pass(&self) -> Arc<RenderPass> {
        self.inner.handle.render_pass.clone()
    }

    pub(crate) fn swapchain_image_count(&self) -> usize {
        self.inner.handle.framebuffers.len()
    }

    pub(crate) fn render_extent(&self) -> [u32; 2] {
        self.inner.handle.swapchain.image_extent()
    }
}
