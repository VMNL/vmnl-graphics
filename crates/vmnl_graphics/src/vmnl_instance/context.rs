// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Public context submodule for the VMNL graphics API.
//!
//! This module exposes the `Context` wrapper around the internal Vulkan
//! instance state.

use super::{
    ContextBuilder, DeviceFeature, GpuCandidate, GpuId, LineWidthLimits, QueueFamilyInfo,
    VMNLInstance,
};
use crate::{
    common::{ColorBlendConfig, ColorBlendOverrides},
    texture::TextureDefaults,
    Key, KeyboardState, Scancode, VMNLResult,
};
use std::rc::Rc;

fn wayland_scancode_name(
    scancode: Scancode,
    mut scancode_for_key: impl FnMut(Key) -> Option<Scancode>,
    mut name_for_key: impl FnMut(Key) -> Option<String>,
    mut name_for_scancode: impl FnMut(Scancode) -> Option<String>,
) -> Option<String> {
    // The bundled GLFW Wayland backend emits an error for a non-printable scancode instead of
    // returning null. Its named-key path returns null without an error for the same physical key.
    if !(0..=255).contains(&scancode.as_raw()) {
        return None;
    }

    if let Some(key) = KeyboardState::named_keys()
        .iter()
        .copied()
        .find(|&key| scancode_for_key(key) == Some(scancode))
    {
        return name_for_key(key);
    }

    name_for_scancode(scancode)
}

/// `Context` is the main struct of the VMNL library, representing the core Vulkan context.
///
/// It is responsible for initializing and managing the Vulkan resources required for rendering operations
/// and provides a high-level interface for the graphical part of the library.
///
/// Device and queue selection default to automatic. [`ContextBuilder`] can
/// require optional device features and can request an exact GPU and graphics
/// queue family through [`DeviceConfig`](super::DeviceConfig); VMNL ranks only
/// candidates meeting all requirements. Under automatic selection, when
/// multiple candidates have equal rank, the selected device follows backend
/// enumeration order and is therefore not deterministic across equal-ranked
/// devices. The resolved GPU identity and queue family are inspectable through
/// [`Context::device_id`], [`Context::queue_family_index`], and
/// [`Context::queue_family_info`].
///
/// Clones share the same internal Vulkan state through `Rc`; they do not create
/// another device. Consequently `Context` is intentionally single-threaded.
///
/// # Example
///
/// ```rust,no_run
/// use vmnl_graphics::{Context, DeviceFeature, Key};
/// use vmnl_graphics::common::ColorBlendConfig;
///
/// # fn main() -> vmnl_graphics::VMNLResult<()> {
/// let context = Context::builder().build()?;
/// println!("Selected GPU {}", context.device_name());
/// let wide_lines = DeviceFeature::WideLines;
/// if context.is_device_feature_supported(wide_lines) {
///     let limits = context.line_width_limits();
///     if context.is_device_feature_enabled(wide_lines) {
///         println!("Wide lines enabled in {}..={} framebuffer units", limits.min, limits.max);
///     } else {
///         println!("Request WideLines to use the device's {}..={} range", limits.min, limits.max);
///     }
/// }
/// if context.is_raw_mouse_motion_supported() {
///     println!("Raw mouse motion is available as an input option");
/// }
///
/// let blend = context.raw_color_blend_defaults().resolve(ColorBlendConfig::opaque());
/// assert_eq!(context.raw_color_blend_config(), blend);
/// if let Some(enabled) = context.texture_defaults().mutable_format_views() {
///     println!("Context default for mutable-format views is {enabled}");
/// }
///
/// let label = context.get_key_name(Key::A).or_else(|| {
///     let scancode = context.get_key_scancode(Key::A)?;
///     context.get_scancode_name(scancode)
/// });
/// if let Some(label) = label {
///     println!("Action shortcut {label}");
/// }
///
/// let released = context.collect_texture_retirements()?;
/// if released > 0 {
///     println!("Retired {released} texture allocations");
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Context {
    /// Inner `VMNLInstance` containing the Vulkan context and resources.
    /// Wrapped in an `Rc` for shared ownership within a single thread.
    pub(crate) inner: Rc<VMNLInstance>,
}

impl Context {
    /// Prepares the default CPU-side configuration without initializing GLFW or Vulkan.
    ///
    /// # Example
    ///
    /// See [`builder` in the shared example](Self#example).
    #[must_use]
    pub fn builder() -> ContextBuilder {
        ContextBuilder::default()
    }

    /// Returns the immutable context policies for texture creation and explicit views.
    ///
    /// # Example
    ///
    /// See [`texture_defaults` in the shared example](Self#example).
    #[must_use]
    pub fn texture_defaults(&self) -> TextureDefaults {
        self.inner.texture_defaults
    }

    /// Returns the blend fields explicitly configured on this context.
    ///
    /// # Example
    ///
    /// See [`raw_color_blend_defaults` in the shared example](Self#example).
    #[must_use]
    pub fn raw_color_blend_defaults(&self) -> ColorBlendOverrides {
        self.inner.raw_color_blend_defaults
    }

    /// Returns the context's complete blend defaults for new raw pipelines.
    ///
    /// # Example
    ///
    /// See [`raw_color_blend_config` in the shared example](Self#example).
    #[must_use]
    pub fn raw_color_blend_config(&self) -> ColorBlendConfig {
        self.raw_color_blend_defaults()
            .resolve(ColorBlendConfig::opaque())
    }

    /// Returns the selected physical device's reported name without allocating.
    ///
    /// The name is diagnostic metadata, not a unique or persistent device identifier.
    ///
    /// # Example
    ///
    /// See [`device_name` in the shared example](Self#example).
    #[must_use]
    pub fn device_name(&self) -> &str {
        &self.inner.physical_device.properties().device_name
    }

    /// Returns the identity of the GPU selected when this context was built.
    ///
    /// Compare against a [`GpuCandidate::id`] from [`Context::enumerate_gpu_candidates`]
    /// or the [`GpuSelection::Exact`](super::GpuSelection::Exact) request to confirm that an exact selection
    /// was honored. The identity remains valid for the lifetime of this context's
    /// Vulkan instance.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, DeviceConfig, GpuSelection};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let candidates = Context::enumerate_gpu_candidates()?;
    /// let id = candidates[0].id();
    /// let context = Context::builder()
    ///     .device(DeviceConfig::default().with_gpu_selection(GpuSelection::Exact(id)))
    ///     .build()?;
    /// assert_eq!(context.device_id(), id);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn device_id(&self) -> GpuId {
        self.inner.gpu_id
    }

    /// Returns the index of the graphics queue family selected for this context.
    ///
    /// The index addresses the family within the GPU returned by
    /// [`Context::device_id`]; use [`Context::queue_family_info`] for its
    /// capabilities.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::Context;
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let family = context.queue_family_info();
    /// assert_eq!(family.index(), context.queue_family_index());
    /// assert!(family.supports_graphics());
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn queue_family_index(&self) -> u32 {
        self.inner.graphics_queue_family_index
    }

    /// Returns the capabilities of the graphics queue family selected for this context.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::Context;
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let family = context.queue_family_info();
    /// assert_eq!(family.index(), context.queue_family_index());
    /// assert!(family.supports_graphics());
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn queue_family_info(&self) -> QueueFamilyInfo {
        let index = self.inner.graphics_queue_family_index as usize;
        QueueFamilyInfo::from_queue_family_properties(
            self.inner.graphics_queue_family_index,
            &self.inner.physical_device.queue_family_properties()[index],
        )
    }

    /// Lists the physical GPU candidates visible to a fresh Vulkan instance.
    ///
    /// This acquires the shared GLFW runtime and creates a temporary Vulkan
    /// instance, so it requires native initialization and can fail before any
    /// candidate is returned; the temporary objects are released before this
    /// returns. Identities in the result are valid for the lifetime of that
    /// temporary instance and are revalidated by
    /// [`ContextBuilder::build`](super::ContextBuilder) when an exact
    /// [`GpuSelection`](super::GpuSelection) is requested. Candidates include every enumerated
    /// physical device; a GPU without the baseline device extensions or a
    /// graphics queue family is still listed but cannot be selected.
    ///
    /// # Errors
    ///
    /// Returns the GLFW or Vulkan initialization error when the temporary
    /// runtime or instance cannot be created.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::Context;
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// for candidate in Context::enumerate_gpu_candidates()? {
    ///     println!("{} {:?} ({:?})", candidate.name(), candidate.gpu_type(), candidate.id());
    ///     for family in candidate.queue_families() {
    ///         if family.supports_graphics() {
    ///             println!("  graphics family {} with {} queues", family.index(), family.queue_count());
    ///         }
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn enumerate_gpu_candidates() -> VMNLResult<Vec<GpuCandidate>> {
        VMNLInstance::enumerate_gpu_candidates()
    }

    /// Returns the selected GPU's line-width range and granularity without allocating.
    ///
    /// The values are immutable and shared by context clones. Hardware support does
    /// not imply that [`DeviceFeature::WideLines`] is enabled. Widths other than
    /// `1.0` require activation; supported widths may be rounded by the driver.
    ///
    /// # Example
    ///
    /// See [`line_width_limits` in the shared example](Self#example).
    #[must_use]
    pub fn line_width_limits(&self) -> LineWidthLimits {
        LineWidthLimits::from_physical_device(&self.inner.physical_device)
    }

    /// Returns whether the selected physical device supports this feature.
    ///
    /// Support does not imply activation on the logical device.
    ///
    /// # Arguments
    ///
    /// - `feature` identifies the capability to query on the selected physical device. See
    ///   [`DeviceFeature`].
    ///
    /// # Example
    ///
    /// See [`is_device_feature_supported` in the shared example](Self#example).
    #[must_use]
    pub fn is_device_feature_supported(&self, feature: DeviceFeature) -> bool {
        feature.is_set_in(self.inner.physical_device.supported_features())
    }

    /// Returns whether this feature is enabled on the context's logical device.
    ///
    /// Activation is immutable for the device lifetime and shared by context clones.
    ///
    /// # Arguments
    ///
    /// - `feature` identifies the capability to check on the active logical device. See
    ///   [`DeviceFeature`].
    ///
    /// # Example
    ///
    /// See [`is_device_feature_enabled` in the shared example](Self#example).
    #[must_use]
    pub fn is_device_feature_enabled(&self, feature: DeviceFeature) -> bool {
        feature.is_set_in(self.inner.device.enabled_features())
    }

    /// Collects deferred texture resources whose initial uploads have completed.
    ///
    /// This polls only uploads attached to textures configured with
    /// [`TextureRetirementPolicy::DeferToContext`](crate::texture::TextureRetirementPolicy).
    /// It does not wait for pending uploads. A backend error may require a blocking cleanup wait
    /// before its resources can be safely retired. Observed upload failures are returned after
    /// cleanup.
    ///
    /// Returns the number of resources collected.
    ///
    /// # Errors
    ///
    /// Returns `TextureUploadFailed` if an initial-upload failure is observed while collecting.
    ///
    /// # Example
    ///
    /// See [`collect_texture_retirements` in the shared example](Self#example).
    pub fn collect_texture_retirements(&self) -> VMNLResult<usize> {
        self.inner.texture_retirements.collect()
    }

    /// Returns the active-layout name of a printable named key.
    ///
    /// The returned UTF-8 name is intended for displaying key bindings. It is not text input and
    /// can change when the keyboard layout changes. Non-printable keys and [`Key::Unknown`] return
    /// `None`. On Wayland, the bundled GLFW backend cannot safely query its XKB state before the
    /// first keyboard event; VMNL returns `None` until [`Window::poll_events`](crate::Window::poll_events)
    /// observes one.
    ///
    /// This call allocates an owned [`String`] when GLFW provides a name.
    ///
    /// # Arguments
    ///
    /// - `key` supplies a named key, for example from a keyboard event. See [`Key`].
    ///
    /// # Example
    ///
    /// See [`get_key_name` in the shared example](Self#example).
    #[inline]
    #[must_use]
    pub fn get_key_name(&self, key: Key) -> Option<String> {
        if !self.inner.keyboard_name_queries_ready.get() {
            return None;
        }

        let key = KeyboardState::to_glfw(key)?;
        glfw::get_key_name(Some(key), None)
    }

    /// Returns the active-layout name of the printable key mapped to a scancode.
    ///
    /// The returned UTF-8 name is intended for displaying key bindings and may change with the
    /// keyboard layout. Invalid, unmapped, and non-printable scancodes return `None`. On Wayland,
    /// VMNL also returns `None` until [`Window::poll_events`](crate::Window::poll_events) observes
    /// the first keyboard event and proves that the bundled GLFW XKB state is ready.
    /// On Wayland, known scancodes are resolved against the named keys first so non-printable
    /// keys return `None` without triggering a spurious GLFW backend error.
    ///
    /// This call allocates an owned [`String`] when GLFW provides a name.
    ///
    /// # Arguments
    ///
    /// - `scancode` supplies a platform scancode, for example from a keyboard event or
    ///   `Context::get_key_scancode`. See [`Scancode`].
    ///
    /// # Example
    ///
    /// See [`get_scancode_name` in the shared example](Self#example).
    #[inline]
    #[must_use]
    pub fn get_scancode_name(&self, scancode: Scancode) -> Option<String> {
        if !self.inner.keyboard_name_queries_ready.get() {
            return None;
        }

        if self.inner.glfw.glfw().get_platform() == glfw::Platform::Wayland {
            return wayland_scancode_name(
                scancode,
                |key| self.get_key_scancode(key),
                |key| self.get_key_name(key),
                |scancode| glfw::get_key_name(None, Some(scancode.as_raw())),
            );
        }

        glfw::get_key_name(None, Some(scancode.as_raw()))
    }

    /// Returns the active platform scancode for a named key.
    ///
    /// [`Key::Unknown`] and named keys unsupported by the active platform return `None`. The
    /// returned value is platform-specific and must not be persisted as a portable identifier.
    /// If several physical scancodes map to this key, this query selects one; events from other
    /// physical variants may carry a different scancode for the same named key.
    ///
    /// # Arguments
    ///
    /// - `key` supplies the VMNL key whose native scancode is requested. See [`Key`].
    ///
    /// # Example
    ///
    /// See [`get_key_scancode` in the shared example](Self#example).
    #[inline]
    #[must_use]
    pub fn get_key_scancode(&self, key: Key) -> Option<Scancode> {
        let key = KeyboardState::to_glfw(key)?;
        glfw::get_key_scancode(Some(key)).map(Scancode::from_raw)
    }

    /// Returns whether raw mouse motion is supported by the active GLFW backend and system.
    ///
    /// This value is stable for the lifetime of GLFW after initialization. Raw motion is
    /// configured per window and only affects motion while its cursor mode is disabled. Bundled
    /// GLFW 3.4 reports it unavailable on Cocoa; X11 requires `XInput` 2.
    ///
    /// # Example
    ///
    /// See [`is_raw_mouse_motion_supported` in the shared example](Self#example).
    #[inline]
    #[must_use]
    pub fn is_raw_mouse_motion_supported(&self) -> bool {
        self.inner.glfw.glfw().supports_raw_motion()
    }

    /// Initializes a new `Context` required for using the graphical part of the library.
    ///
    /// Returns a `VMNLResult<Self>` containing the initialized `Context` on success.
    ///
    /// # Errors
    ///
    /// Returns an error if GLFW cannot initialize, another thread owns the active GLFW runtime,
    /// or a Vulkan initialization step fails, such as instance creation, physical-device
    /// selection, or logical-device creation.
    ///
    /// This call creates Vulkan instance/device/queue and allocator state. Its
    /// allocation count and initialization latency are not specified.
    ///
    /// GLFW initialization is shared with any active [`InputRuntime`](crate::InputRuntime).
    /// Without one, this call initializes GLFW with default initialization settings.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use vmnl_graphics::{Context, RenderMode, Window};
    /// use vmnl_graphics::common::Rgba;
    /// use vmnl_graphics::d2::{Shape, Vector2f};
    ///
    /// # fn main() -> vmnl_graphics::VMNLResult<()> {
    /// let context = Context::new()?;
    /// let mut window = Window::builder()
    ///     .title("VMNL")
    ///     .size(800, 600)
    ///     .build(&context)?;
    ///
    /// let triangle = Shape::triangle(
    ///     Vector2f { x: 100.0, y: 100.0 },
    ///     Vector2f { x: 300.0, y: 100.0 },
    ///     Vector2f { x: 200.0, y: 300.0 },
    /// )
    /// .vertex_colors(
    ///     Rgba::new(255, 0, 0, 255),
    ///     Rgba::new(0, 255, 0, 255),
    ///     Rgba::new(0, 0, 255, 255),
    /// )
    /// .build(&context)?;
    ///
    /// while window.is_open() {
    ///     for event in window.poll_events() {
    ///         println!("{event:?}");
    ///     }
    ///     window.render()
    ///         .mode(RenderMode::PerObject)
    ///         .draw2d([&triangle])
    ///         .submit()?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn new() -> VMNLResult<Self> {
        Self::builder().build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn wayland_non_printable_scancode_avoids_raw_name_lookup() {
        let raw_called = Cell::new(false);
        let name = wayland_scancode_name(
            Scancode::from_raw(29),
            |key| (key == Key::LeftControl).then_some(Scancode::from_raw(29)),
            |key| {
                assert_eq!(key, Key::LeftControl);
                None
            },
            |_| {
                raw_called.set(true);
                None
            },
        );
        assert_eq!(name, None);
        assert!(!raw_called.get());
    }

    #[test]
    fn wayland_printable_scancode_uses_named_key_and_unknown_falls_back() {
        let unexpected_call = Cell::new(false);
        let mapped = wayland_scancode_name(
            Scancode::from_raw(30),
            |key| (key == Key::A).then_some(Scancode::from_raw(30)),
            |key| {
                assert_eq!(key, Key::A);
                Some("a".to_owned())
            },
            |_| {
                unexpected_call.set(true);
                None
            },
        );
        assert_eq!(mapped.as_deref(), Some("a"));
        assert!(!unexpected_call.get());

        let unknown = wayland_scancode_name(
            Scancode::from_raw(254),
            |_| None,
            |_| {
                unexpected_call.set(true);
                None
            },
            |scancode| {
                assert_eq!(scancode.as_raw(), 254);
                Some("é".to_owned())
            },
        );
        assert_eq!(unknown.as_deref(), Some("é"));
        assert!(!unexpected_call.get());
    }

    #[test]
    fn wayland_invalid_scancode_never_calls_glfw() {
        let called = Cell::new(false);
        for raw in [-1, 256] {
            assert_eq!(
                wayland_scancode_name(
                    Scancode::from_raw(raw),
                    |_| {
                        called.set(true);
                        None
                    },
                    |_| {
                        called.set(true);
                        None
                    },
                    |_| {
                        called.set(true);
                        None
                    },
                ),
                None
            );
        }
        assert!(!called.get());
    }
}
