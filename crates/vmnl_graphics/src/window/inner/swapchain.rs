// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Vulkan swapchain and image-view creation helpers.

use super::VMNLWindow;
use crate::window::{
    swapchain_config::validate_actual_count, PresentMode, PresentModeRequest, SwapchainConfig,
    SwapchainInfo, WindowOptions,
};
use crate::{
    ColorFormat, SurfaceColorInfo, SurfaceColorPair, SurfaceColorSpace, VMNLError, VMNLErrorKind,
    VMNLResult,
};
use ash::vk;
use std::sync::Arc;
use vulkano::{
    device::{Device, DeviceExtensions},
    format::{Format, FormatFeatures},
    image::{
        view::{ImageView, ImageViewCreateInfo, ImageViewType},
        Image, ImageUsage,
    },
    instance::InstanceExtensions,
    render_pass::Framebuffer,
    swapchain::{
        ColorSpace, PresentMode as VkPresentMode, Surface, SurfaceCapabilities, SurfaceInfo,
        Swapchain, SwapchainCreateInfo,
    },
    Validated, VulkanError, VulkanObject,
};

type SwapchainImages = (Arc<Swapchain>, Vec<Arc<Image>>);

/// Tracks replacement progress separately from ordinary resize/out-of-date requests.
#[derive(Default)]
pub(crate) enum SwapchainReplacement {
    #[default]
    Ready,
    /// The current swapchain has never been acquired from. Framebuffers still need to be built.
    PendingFramebuffers(Vec<Arc<Image>>),
    /// Native creation failed after retiring the only swapchain. Its in-flight owners stay alive.
    Retired,
}

impl VMNLWindow {
    /// Creates an image view for each swapchain image.
    ///
    /// Returns a vector of `Arc<ImageView>` corresponding to each swapchain image.
    ///
    /// # Arguments
    /// - `images`: A slice of Vulkan images obtained from the swapchain.
    ///
    /// # Sources
    /// <https://docs.rs/vulkano/latest/vulkano/image/view/index.html>
    pub(super) fn create_image_views(images: &[Arc<Image>]) -> VMNLResult<Vec<Arc<ImageView>>> {
        images
            .iter()
            .map(|image| {
                ImageView::new(
                    image.clone(),
                    ImageViewCreateInfo {
                        view_type: ImageViewType::Dim2d,
                        format: image.format(),
                        subresource_range: image.subresource_range(),
                        ..Default::default()
                    },
                )
                .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanImageViewCreationFailed))
            })
            .collect()
    }

    /// Creates a Vulkan swapchain for the given surface and device, returning the swapchain and its images.
    ///
    /// Returns the swapchain images and the selection snapshot used to create them.
    ///
    /// # Arguments
    /// - `device`: Vulkan logical device used to create the swapchain and query surface capabilities.
    /// - `surface`: Vulkan surface representing the OS window to present rendered images to.
    /// - `window_extent`: Desired dimensions of the swapchain images, typically matching the window size.
    /// - `options`: Desired surface color and presentation policies.
    ///
    /// # Sources
    /// <https://docs.rs/vulkano/latest/vulkano/swapchain/index.html>
    pub(super) fn create_swapchain(
        device: &Arc<Device>,
        surface: &Arc<Surface>,
        window_extent: [u32; 2],
        options: &WindowOptions,
    ) -> VMNLResult<(SwapchainImages, SurfaceColorInfo, SwapchainInfo)> {
        Self::create_swapchain_with(device, surface, window_extent, options, |images| {
            images.0.image_count()
        })
    }

    fn create_swapchain_with(
        device: &Arc<Device>,
        surface: &Arc<Surface>,
        window_extent: [u32; 2],
        options: &WindowOptions,
        actual_count: impl FnOnce(&SwapchainImages) -> u32,
    ) -> VMNLResult<(SwapchainImages, SurfaceColorInfo, SwapchainInfo)> {
        let surface_capabilities: SurfaceCapabilities = device
            .physical_device()
            .surface_capabilities(surface, SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSurfaceCreationFailed))?;
        let surface_pairs = device
            .physical_device()
            .surface_formats(surface, SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSurfaceColorQueryFailed))?
            .into_iter()
            .filter(|&(_, space)| {
                surface_color_space_enabled(
                    space,
                    device.instance().enabled_extensions(),
                    device.enabled_extensions(),
                )
            })
            .map(|(format, space)| {
                SurfaceColorPair::new(ColorFormat(format.into()), SurfaceColorSpace(space.into()))
            })
            .collect::<Vec<_>>();
        let supported_present_modes = device
            .physical_device()
            .surface_present_modes(surface, SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSurfaceCreationFailed))?;
        let selected_present_mode = options.present_mode.select_vk(&supported_present_modes)?;
        let selection = options.surface_color.select(&surface_pairs, |format| {
            surface_format_supports_blending(device, format)
        })?;
        let image_format = selection
            .pair()
            .format()
            .0
            .try_into()
            .map_err(|()| VMNLError::new(VMNLErrorKind::VulkanFormatNotSupported))?;
        let image_color_space = selection
            .pair()
            .color_space()
            .0
            .try_into()
            .map_err(|()| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?;
        let mut swapchain_create_info = SwapchainCreateInfo {
            min_image_count: 2,
            image_format,
            image_color_space,
            image_usage: ImageUsage::COLOR_ATTACHMENT,
            present_mode: selected_present_mode,
            ..Default::default()
        };
        update_surface_options(
            &mut swapchain_create_info,
            window_extent,
            &surface_capabilities,
            options.swapchain,
        )?;
        log::debug!(
            "creating swapchain: extent={}x{}, images={}, surface_color={selection:?}, requested_present_mode={:?}, selected_present_mode={selected_present_mode:?}",
            swapchain_create_info.image_extent[0],
            swapchain_create_info.image_extent[1],
            swapchain_create_info.min_image_count,
            options.present_mode,
        );
        let images = Swapchain::new(device.clone(), surface.clone(), swapchain_create_info)
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSwapchainCreationFailed))?;
        validate_actual_count(options.swapchain.image_count_value(), actual_count(&images))?;
        let info = swapchain_info(&images.0, options.swapchain, options.present_mode)?;
        Ok((images, selection, info))
    }

    /// Requeries surface color pairs. Vulkano caches its typed query for the surface lifetime.
    pub(crate) fn surface_color_pairs(&self) -> VMNLResult<Vec<SurfaceColorPair>> {
        let instance = &self.handle.vmnl_instance.instance;
        let physical_device = self.handle.vmnl_instance.physical_device.handle();
        let surface = self.handle.swapchain.surface().handle();
        let query = instance
            .fns()
            .khr_surface
            .get_physical_device_surface_formats_khr;
        loop {
            let mut count = 0;
            // SAFETY: This window owns a live surface and physical device from the same instance.
            // KHR_surface was enabled for window creation, and this device was checked for
            // presentation support. The null output asks Vulkan to write only the live count.
            unsafe {
                query(
                    physical_device,
                    surface,
                    &raw mut count,
                    std::ptr::null_mut(),
                )
            }
            .result()
            .map_err(surface_color_query_error)?;
            let mut pairs = vec![vk::SurfaceFormatKHR::default(); count as usize];
            // SAFETY: Same live device and surface. The slice has count writable entries,
            // and Vulkan reports INCOMPLETE instead of writing beyond that capacity.
            match unsafe { query(physical_device, surface, &raw mut count, pairs.as_mut_ptr()) } {
                vk::Result::SUCCESS => {
                    pairs.truncate(count as usize);
                    return Ok(pairs.into_iter().map(SurfaceColorPair::from_vk).collect());
                }
                vk::Result::INCOMPLETE => (),
                error => return Err(surface_color_query_error(error)),
            }
        }
    }

    /// Bypasses Vulkano's per-surface present-mode cache for recreation validation.
    fn current_present_modes(&self) -> VMNLResult<Vec<VkPresentMode>> {
        let instance = &self.handle.vmnl_instance.instance;
        let physical_device = self.handle.vmnl_instance.physical_device.handle();
        let surface = self.handle.swapchain.surface().handle();
        let query = instance
            .fns()
            .khr_surface
            .get_physical_device_surface_present_modes_khr;
        loop {
            let mut count = 0;
            // SAFETY: Physical device and live surface belong to the same instance. A null
            // output requests only the count of supported modes.
            unsafe {
                query(
                    physical_device,
                    surface,
                    &raw mut count,
                    std::ptr::null_mut(),
                )
            }
            .result()
            .map_err(surface_color_query_error)?;
            let mut modes = vec![vk::PresentModeKHR::default(); count as usize];
            // SAFETY: The vector contains count writable entries. Vulkan writes no more than
            // that capacity and signals INCOMPLETE if the surface report grew.
            match unsafe { query(physical_device, surface, &raw mut count, modes.as_mut_ptr()) } {
                vk::Result::SUCCESS => {
                    modes.truncate(count as usize);
                    return Ok(modes
                        .into_iter()
                        .filter_map(|mode| mode.try_into().ok())
                        .collect());
                }
                vk::Result::INCOMPLETE => (),
                error => return Err(surface_color_query_error(error)),
            }
        }
    }

    pub(crate) fn is_surface_color_pair_selectable(
        &self,
        pair: SurfaceColorPair,
    ) -> VMNLResult<bool> {
        let device = &self.handle.vmnl_instance.device;
        let Ok(space) = ColorSpace::try_from(pair.color_space().0) else {
            return Ok(false);
        };
        if !surface_color_space_enabled(
            space,
            device.instance().enabled_extensions(),
            device.enabled_extensions(),
        ) || !self.surface_color_pairs()?.contains(&pair)
        {
            return Ok(false);
        }
        surface_format_supports_blending(device, pair.format())
    }

    /// Recreates the swapchain images and framebuffers for the current framebuffer extent.
    ///
    /// The render pass and graphics pipelines remain valid because recreation preserves the
    /// existing swapchain format; only resources that reference individual swapchain images are
    /// replaced.
    pub(crate) fn recreate_swapchain(&mut self) -> VMNLResult<()> {
        self.recreate_swapchain_with(
            Self::get_framebuffer_size,
            Self::surface_color_pairs,
            Self::current_present_modes,
            Self::build_swapchain_framebuffers,
        )
    }

    fn recreate_swapchain_with(
        &mut self,
        framebuffer_size: impl FnOnce(&Self) -> (u32, u32),
        query_surface_pairs: impl FnOnce(&Self) -> VMNLResult<Vec<SurfaceColorPair>>,
        query_present_modes: impl FnOnce(&Self) -> VMNLResult<Vec<VkPresentMode>>,
        build_framebuffers: impl FnOnce(&Self, &[Arc<Image>]) -> VMNLResult<Vec<Arc<Framebuffer>>>,
    ) -> VMNLResult<()> {
        self.state.swapchain_recreation_requested = true;
        if matches!(
            self.handle.swapchain_replacement,
            SwapchainReplacement::Retired
        ) {
            return Err(VMNLError::new(
                VMNLErrorKind::SwapchainRecreationRequiresNewWindow,
            ));
        }
        let (width, height) = framebuffer_size(self);
        if width == 0 || height == 0 {
            return Err(VMNLError::new(VMNLErrorKind::VulkanOutOfDate));
        }
        let pair = self.config.surface_color_info.pair();
        if !query_surface_pairs(self)?.contains(&pair) {
            return Err(VMNLError::new(VMNLErrorKind::SurfaceColorPairLost { pair }));
        }

        let swapchain = &self.handle.swapchain;
        // Vulkano queries capabilities directly; formats and present modes are cached.
        let capabilities = self
            .handle
            .vmnl_instance
            .physical_device
            .surface_capabilities(swapchain.surface(), SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSwapchainCreationFailed))?;
        let mut create_info = swapchain.create_info();
        let present_modes = query_present_modes(self)?;
        let present_mode = self
            .config
            .swapchain_info
            .present_request
            .select_vk(&present_modes)?;
        let has_present_mode_changed = create_info.present_mode != present_mode;
        create_info.present_mode = present_mode;
        let surface_options_changed = update_surface_options(
            &mut create_info,
            [width, height],
            &capabilities,
            self.config.swapchain_info.requested,
        )?;
        if !matches!(
            self.handle.swapchain_replacement,
            SwapchainReplacement::PendingFramebuffers(_)
        ) || surface_options_changed
            || has_present_mode_changed
        {
            self.replace_swapchain_images(create_info, &present_modes)?;
        }

        let SwapchainReplacement::PendingFramebuffers(images) = &self.handle.swapchain_replacement
        else {
            return Err(VMNLError::new(VMNLErrorKind::VulkanSwapchainCreationFailed));
        };
        self.handle.framebuffers = build_framebuffers(self, images)?;
        if self.config.render_target.depth_value().is_some() {
            self.handle.depth_frame_completions = vec![None; images.len()];
        }
        self.config.swapchain_info = swapchain_info(
            &self.handle.swapchain,
            self.config.swapchain_info.requested,
            self.config.swapchain_info.present_request,
        )?;
        self.handle.swapchain_replacement = SwapchainReplacement::Ready;
        self.state.swapchain_recreation_requested = false;
        Ok(())
    }

    fn replace_swapchain_images(
        &mut self,
        create_info: SwapchainCreateInfo,
        present_modes: &[VkPresentMode],
    ) -> VMNLResult<()> {
        self.replace_swapchain_images_with(
            create_info,
            |old, info| recreate_current_swapchain(old, info, present_modes),
            |images| images.0.image_count(),
        )
    }

    fn replace_swapchain_images_with(
        &mut self,
        create_info: SwapchainCreateInfo,
        replace: impl FnOnce(
            &Arc<Swapchain>,
            SwapchainCreateInfo,
        ) -> Result<SwapchainImages, Validated<VulkanError>>,
        actual_count: impl FnOnce(&SwapchainImages) -> u32,
    ) -> VMNLResult<()> {
        self.state.swapchain_recreation_requested = true;
        match replace(&self.handle.swapchain, create_info) {
            Ok((swapchain, images)) => {
                let images = (swapchain, images);
                self.validate_recreated_count(actual_count(&images))?;
                let (swapchain, images) = images;
                self.handle.swapchain = swapchain;
                self.handle.swapchain_replacement =
                    SwapchainReplacement::PendingFramebuffers(images);
                Ok(())
            }
            Err(error) => {
                if matches!(error, Validated::Error(_)) {
                    // Vulkano retires the original before calling Vulkan. An error after that
                    // point cannot restore it, and the original may still own submitted work.
                    self.handle.swapchain_replacement = SwapchainReplacement::Retired;
                    self.state.is_ready = false;
                }
                Err(surface_error(
                    &error,
                    VMNLErrorKind::VulkanSwapchainCreationFailed,
                ))
            }
        }
    }

    fn validate_recreated_count(&mut self, actual: u32) -> VMNLResult<()> {
        if let Err(error) = validate_actual_count(
            self.config.swapchain_info.requested.image_count_value(),
            actual,
        ) {
            // The old swapchain was passed to Vulkan and is retired. The caller drops the
            // unacquired candidate; this window retains in-flight owners until destruction.
            self.handle.swapchain_replacement = SwapchainReplacement::Retired;
            self.state.is_ready = false;
            self.state.swapchain_recreation_requested = true;
            return Err(error);
        }
        Ok(())
    }

    fn build_swapchain_framebuffers(
        &self,
        images: &[Arc<Image>],
    ) -> VMNLResult<Vec<Arc<Framebuffer>>> {
        let image_views = Self::create_image_views(images)?;
        Self::create_framebuffers(
            &image_views,
            &self.handle.render_pass,
            &self.handle.vmnl_instance.memory_allocator,
            self.config.render_target,
        )
    }
}

/// Recreates with current support while retaining Vulkano validation for every other field.
fn recreate_current_swapchain(
    old: &Arc<Swapchain>,
    info: SwapchainCreateInfo,
    present_modes: &[VkPresentMode],
) -> Result<SwapchainImages, Validated<VulkanError>> {
    recreate_current_swapchain_with(old, info, present_modes, Swapchain::recreate)
}

fn recreate_current_swapchain_with(
    old: &Arc<Swapchain>,
    info: SwapchainCreateInfo,
    present_modes: &[VkPresentMode],
    validate_and_recreate: impl FnOnce(
        &Arc<Swapchain>,
        SwapchainCreateInfo,
    ) -> Result<SwapchainImages, Validated<VulkanError>>,
) -> Result<SwapchainImages, Validated<VulkanError>> {
    match validate_and_recreate(old, info.clone()) {
        Err(Validated::ValidationError(error))
            if error.vuids == ["VUID-VkSwapchainCreateInfoKHR-presentMode-01281"]
                && present_modes.contains(&info.present_mode)
                && info.present_modes.is_empty()
                && info.scaling_behavior.is_none()
                && info.present_gravity.is_none() =>
        {
            // SAFETY: In pinned vmnl_vulkano 0.35.2-vmnl.3, this exact validation error occurs
            // after device, create-info, surface, format, usage, count, transform and alpha
            // validation. The only remaining checks concern the optional modes/scaling/gravity
            // excluded above. The fresh query replaces only the stale present-mode membership
            // check. Validation has not retired old; VMNL rejects already-retired windows before
            // reaching here. Exclusive window-thread access serializes replacement, while Vulkano
            // owns retirement, image enumeration, cleanup and the existing in-flight resources.
            unsafe { old.recreate_unchecked(info) }.map_err(Validated::Error)
        }
        result => result,
    }
}

/// Resolves automatic parameters against the current surface, leaving explicit choices intact.
/// Returns whether a pending replacement would need a different swapchain.
fn update_surface_options(
    info: &mut SwapchainCreateInfo,
    window_extent: [u32; 2],
    capabilities: &SurfaceCapabilities,
    config: SwapchainConfig,
) -> VMNLResult<bool> {
    if window_extent.contains(&0) || capabilities.max_image_extent.contains(&0) {
        return Err(VMNLError::new(VMNLErrorKind::VulkanOutOfDate));
    }
    let extent = capabilities.current_extent.unwrap_or_else(|| {
        std::array::from_fn(|axis| {
            window_extent[axis].clamp(
                capabilities.min_image_extent[axis],
                capabilities.max_image_extent[axis],
            )
        })
    });
    if extent.contains(&0) {
        return Err(VMNLError::new(VMNLErrorKind::VulkanOutOfDate));
    }
    // Keep a valid minimum request because raw frame uniforms depend on the actual image count.
    let (image_count, composite_alpha) = config.resolve(
        capabilities.min_image_count,
        capabilities.max_image_count,
        capabilities.supported_composite_alpha,
        Some(info.min_image_count),
    )?;
    let composite_alpha = composite_alpha.to_vk();
    let transform = capabilities.current_transform;

    let changed = info.image_extent != extent
        || info.min_image_count != image_count
        || info.composite_alpha != composite_alpha
        || info.pre_transform != transform;
    info.image_extent = extent;
    info.min_image_count = image_count;
    info.composite_alpha = composite_alpha;
    info.pre_transform = transform;
    Ok(changed)
}

fn swapchain_info(
    swapchain: &Swapchain,
    requested: SwapchainConfig,
    present_request: PresentModeRequest,
) -> VMNLResult<SwapchainInfo> {
    let present_mode = PresentMode::from_vk(swapchain.present_mode())
        .ok_or_else(|| VMNLError::new(VMNLErrorKind::VulkanUnsupportedFeature))?;
    let composite_alpha = crate::CompositeAlphaMode::from_vk(swapchain.composite_alpha())
        .ok_or_else(|| VMNLError::new(VMNLErrorKind::VulkanUnsupportedFeature))?;
    Ok(SwapchainInfo {
        requested,
        creation_minimum: swapchain.create_info().min_image_count,
        image_count: swapchain.image_count(),
        composite_alpha,
        present_request,
        present_mode,
        present_fallback: matches!(present_request, PresentModeRequest::Preferred(mode) if mode != present_mode),
    })
}

fn surface_format_supports_blending(device: &Device, format: ColorFormat) -> VMNLResult<bool> {
    let Ok(format) = Format::try_from(format.0) else {
        return Ok(false);
    };
    // Every window creates both 2D variants, including the alpha-blended pipeline.
    let features = device
        .physical_device()
        .format_properties(format)
        .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?
        .optimal_tiling_features;
    Ok(features.contains(FormatFeatures::COLOR_ATTACHMENT_BLEND))
}

fn surface_color_space_enabled(
    space: ColorSpace,
    instance_extensions: &InstanceExtensions,
    device_extensions: &DeviceExtensions,
) -> bool {
    // Drivers can report extended spaces even when their swapchain extension is inactive.
    // Mirror ColorSpace's requirements in the pinned Vulkano swapchain validation.
    match space {
        ColorSpace::SrgbNonLinear => true,
        ColorSpace::DisplayNative => device_extensions.amd_display_native_hdr,
        _ => instance_extensions.ext_swapchain_colorspace,
    }
}

fn surface_color_query_error(error: vk::Result) -> VMNLError {
    surface_error(
        &VulkanError::from(error).into(),
        VMNLErrorKind::VulkanSurfaceColorQueryFailed,
    )
}

fn surface_error(error: &Validated<VulkanError>, fallback: VMNLErrorKind) -> VMNLError {
    log::debug!("Vulkan surface/swapchain operation failed: {error}");
    VMNLError::new(match error {
        Validated::Error(VulkanError::SurfaceLost) => VMNLErrorKind::VulkanSurfaceLost,
        Validated::Error(VulkanError::DeviceLost) => VMNLErrorKind::VulkanDeviceLost,
        Validated::Error(VulkanError::OutOfHostMemory | VulkanError::OutOfDeviceMemory) => {
            VMNLErrorKind::VulkanOutOfMemory
        }
        _ => fallback,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CompositeAlphaPolicy, Context, PresentModeRequest, SurfaceColorConfig, SwapchainConfig,
        SwapchainImageCount, Window,
    };
    use vulkano::swapchain::{CompositeAlpha, CompositeAlphas, SurfaceTransform};

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn public_swapchain_snapshot_matches_created_properties_across_resize() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder()
            .size(640, 480)
            .swapchain(SwapchainConfig::default().image_count(SwapchainImageCount::Minimum(2)))
            .present_mode(PresentMode::Fifo)
            .build(&context)?;
        for size in [(640, 480), (800, 600)] {
            window.set_size(size.0, size.1)?;
            window.render().submit()?;
            let info = window.swapchain_info();
            let backend = &window.inner.handle.swapchain;
            assert_eq!(info.image_count(), backend.image_count());
            assert_eq!(
                info.creation_minimum(),
                backend.create_info().min_image_count
            );
            assert_eq!(info.composite_alpha().to_vk(), backend.composite_alpha());
            assert_eq!(
                info.present_mode().explicit_vk(),
                Some(backend.present_mode())
            );
            assert_eq!(
                info.present_request(),
                PresentModeRequest::Strict(PresentMode::Fifo)
            );
            assert!(!info.used_present_fallback());
            assert_eq!(
                info.requested().image_count_value(),
                SwapchainImageCount::Minimum(2)
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn supported_exact_alpha_and_count_are_inspectable() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let original = Window::builder().size(640, 480).build(&context)?;
        let alpha = original.swapchain_info().composite_alpha();
        let actual = original.swapchain_info().image_count();
        let config = SwapchainConfig::default()
            .image_count(SwapchainImageCount::Exact(actual))
            .composite_alpha(CompositeAlphaPolicy::Exact(alpha));
        let candidate = Window::builder()
            .size(640, 480)
            .swapchain(config)
            .build(&context);
        match candidate {
            Ok(window) => {
                assert_eq!(window.swapchain_info().requested(), config);
                assert_eq!(window.swapchain_info().image_count(), actual);
                assert_eq!(window.swapchain_info().composite_alpha(), alpha);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    VMNLErrorKind::SwapchainImageCountMismatch { .. }
                ) =>
            {
                log::info!("driver created a different number of images for exact request");
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display; injects a post-creation count mismatch."]
    fn recreated_exact_mismatch_retires_window_and_preserves_last_snapshot() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let old_swapchain = Arc::clone(&window.inner.handle.swapchain);
        let requested = old_swapchain.image_count();
        window.inner.config.swapchain_info.requested =
            SwapchainConfig::default().image_count(SwapchainImageCount::Exact(requested));
        let installed = window.swapchain_info();
        let framebuffers = window.inner.handle.framebuffers.clone();
        let completion = window
            .inner
            .handle
            .previous_frame_end
            .as_ref()
            .map(|future| std::ptr::from_ref(future.as_ref()).cast::<()>());
        assert!(completion.is_some());
        let mut candidate_swapchain = std::sync::Weak::new();
        let mut candidate_image = std::sync::Weak::new();
        let modes = window.inner.current_present_modes()?;
        let mismatch = window.inner.replace_swapchain_images_with(
            old_swapchain.create_info(),
            |old, info| recreate_current_swapchain(old, info, &modes),
            |images| {
                candidate_swapchain = Arc::downgrade(&images.0);
                candidate_image = Arc::downgrade(&images.1[0]);
                requested + 1
            },
        );
        assert!(
            matches!(mismatch, Err(error) if matches!(error.kind(), VMNLErrorKind::SwapchainImageCountMismatch { requested, actual } if *requested == installed.image_count() && *actual == installed.image_count() + 1))
        );
        assert!(matches!(
            window.inner.handle.swapchain_replacement,
            SwapchainReplacement::Retired
        ));
        assert!(!window.is_ready());
        assert!(Arc::ptr_eq(&old_swapchain, &window.inner.handle.swapchain));
        assert_eq!(window.swapchain_info(), installed);
        assert!(candidate_swapchain.upgrade().is_none());
        assert!(candidate_image.upgrade().is_none());
        assert_eq!(
            completion,
            window
                .inner
                .handle
                .previous_frame_end
                .as_ref()
                .map(|future| std::ptr::from_ref(future.as_ref()).cast::<()>())
        );
        assert_eq!(framebuffers.len(), window.inner.handle.framebuffers.len());
        assert!(framebuffers
            .iter()
            .zip(&window.inner.handle.framebuffers)
            .all(|(before, after)| Arc::ptr_eq(before, after)));
        assert!(matches!(vulkano::swapchain::acquire_next_image(
            old_swapchain, Some(std::time::Duration::ZERO)
        ), Err(Validated::ValidationError(error))
            if error.vuids.contains(&"VUID-VkAcquireNextImageInfoKHR-swapchain-01675")));
        assert!(
            matches!(window.render().submit(), Err(error) if matches!(error.kind(), VMNLErrorKind::SwapchainRecreationRequiresNewWindow))
        );
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display; injects an initial post-creation count mismatch."]
    fn initial_exact_mismatch_drops_native_candidate_and_images() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut existing = Window::builder().size(640, 480).build(&context)?;
        let requested = existing.swapchain_info().image_count();
        let (native, _events) = VMNLWindow::init_window(
            existing.inner.handle.instance.clone(),
            640,
            480,
            "exact-count cleanup",
        )?;
        let surface = VMNLWindow::create_surface(&context.inner.instance, &native)?;
        let options = WindowOptions {
            swapchain: SwapchainConfig::default()
                .image_count(SwapchainImageCount::Exact(requested)),
            ..Default::default()
        };
        let mut candidate_swapchain = std::sync::Weak::new();
        let mut candidate_image = std::sync::Weak::new();
        let result = VMNLWindow::create_swapchain_with(
            &context.inner.device,
            &surface,
            [640, 480],
            &options,
            |images| {
                candidate_swapchain = Arc::downgrade(&images.0);
                candidate_image = Arc::downgrade(&images.1[0]);
                requested + 1
            },
        );
        assert!(matches!(result, Err(error) if matches!(error.kind(),
            VMNLErrorKind::SwapchainImageCountMismatch { requested: count, actual }
            if *count == requested && *actual == requested + 1)));
        assert!(candidate_swapchain.upgrade().is_none());
        assert!(candidate_image.upgrade().is_none());
        // Prove cleanup released the surface for a subsequent initial creation.
        let ((retry, images), _, _) = VMNLWindow::create_swapchain(
            &context.inner.device,
            &surface,
            [640, 480],
            &WindowOptions::default(),
        )?;
        drop(images);
        drop(retry);
        existing.render().submit()
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display; injects a failure after native retirement."]
    fn native_replacement_failure_retains_owners_and_requires_a_new_window() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let installed = window.swapchain_info();
        let old = Arc::clone(&window.inner.handle.swapchain);
        let framebuffer = Arc::clone(&window.inner.handle.framebuffers[0]);
        let completion = window
            .inner
            .handle
            .previous_frame_end
            .as_ref()
            .map(|future| std::ptr::from_ref(future.as_ref()).cast::<()>());
        assert!(completion.is_some());
        let modes = window.inner.current_present_modes()?;
        let mut candidate = std::sync::Weak::new();
        let mut has_count_been_checked = false;
        let result = window.inner.replace_swapchain_images_with(
            old.create_info(),
            |old, info| {
                let images = recreate_current_swapchain(old, info, &modes)?;
                candidate = Arc::downgrade(&images.0);
                // Model a native failure after retirement, with an actual retired old swapchain.
                drop(images);
                Err(Validated::Error(VulkanError::OutOfDeviceMemory))
            },
            |images| {
                has_count_been_checked = true;
                images.0.image_count()
            },
        );
        assert!(
            matches!(result, Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfMemory))
        );
        assert!(!has_count_been_checked);
        assert!(candidate.upgrade().is_none());
        assert!(!window.is_ready());
        assert_eq!(window.swapchain_info(), installed);
        assert!(Arc::ptr_eq(&old, &window.inner.handle.swapchain));
        assert!(Arc::ptr_eq(
            &framebuffer,
            &window.inner.handle.framebuffers[0]
        ));
        assert_eq!(
            completion,
            window
                .inner
                .handle
                .previous_frame_end
                .as_ref()
                .map(|future| std::ptr::from_ref(future.as_ref()).cast::<()>())
        );
        assert!(matches!(vulkano::swapchain::acquire_next_image(
            old, Some(std::time::Duration::ZERO)
        ), Err(Validated::ValidationError(error))
            if error.vuids.contains(&"VUID-VkAcquireNextImageInfoKHR-swapchain-01675")));
        assert!(matches!(window.render().submit(), Err(error)
            if matches!(error.kind(), VMNLErrorKind::SwapchainRecreationRequiresNewWindow)));
        let mut rebuilt = Window::builder().size(640, 480).build(&context)?;
        rebuilt.render().submit()
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display; injects Vulkano's stale-cache validation error."]
    fn fresh_present_support_overrides_only_the_cached_mode_rejection() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder()
            .size(640, 480)
            .present_mode(PresentMode::Fifo)
            .build(&context)?;
        window.render().submit()?;
        let old = Arc::clone(&window.inner.handle.swapchain);
        let cached_rejection = |_: &Arc<Swapchain>, _: SwapchainCreateInfo| {
            Err(Validated::ValidationError(Box::new(
                vulkano::ValidationError {
                    vuids: &["VUID-VkSwapchainCreateInfoKHR-presentMode-01281"],
                    ..Default::default()
                },
            )))
        };
        let unsupported =
            recreate_current_swapchain_with(&old, old.create_info(), &[], cached_rejection);
        assert!(matches!(unsupported, Err(Validated::ValidationError(_))));
        // Rejection before replacement leaves the original renderable.
        window.render().submit()?;
        let modes = window.inner.current_present_modes()?;
        let unrelated = recreate_current_swapchain_with(&old, old.create_info(), &modes, |_, _| {
            Err(Validated::ValidationError(Box::new(
                vulkano::ValidationError {
                    vuids: &["VUID-VkSwapchainCreateInfoKHR-minImageCount-01272"],
                    ..Default::default()
                },
            )))
        });
        assert!(matches!(unrelated, Err(Validated::ValidationError(error))
            if error.vuids == ["VUID-VkSwapchainCreateInfoKHR-minImageCount-01272"]));
        window.render().submit()?;
        window.inner.replace_swapchain_images_with(
            old.create_info(),
            |old, info| recreate_current_swapchain_with(old, info, &modes, cached_rejection),
            |images| images.0.image_count(),
        )?;
        window.render().submit()?;
        assert!(!Arc::ptr_eq(&old, &window.inner.handle.swapchain));
        assert_eq!(window.swapchain_info().present_mode(), PresentMode::Fifo);
        Ok(())
    }

    #[test]
    fn display_p3_remains_in_the_report_when_its_extension_is_disabled() {
        let pair = SurfaceColorPair::from_vk(vk::SurfaceFormatKHR {
            format: vk::Format::B8G8R8A8_SRGB,
            color_space: vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        });
        assert_eq!(pair.color_space().to_string(), "DisplayP3NonLinear");
        let space = ColorSpace::DisplayP3NonLinear;
        assert_eq!(ColorSpace::try_from(pair.color_space().0), Ok(space));
        let mut instance_extensions = InstanceExtensions::empty();
        let device_extensions = DeviceExtensions::empty();
        assert!(!surface_color_space_enabled(
            space,
            &instance_extensions,
            &device_extensions
        ));
        instance_extensions.ext_swapchain_colorspace = true;
        assert!(surface_color_space_enabled(
            space,
            &instance_extensions,
            &device_extensions
        ));
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn unavailable_exact_pair_rejects_window_build_and_preserves_the_context() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut existing = Window::builder().size(640, 480).build(&context)?;
        existing.render().submit()?;
        let selected = existing.surface_color_info().pair();
        // vkGetPhysicalDeviceSurfaceFormatsKHR never reports VK_FORMAT_UNDEFINED.
        let requested =
            SurfaceColorConfig::exact(ColorFormat(vk::Format::UNDEFINED), selected.color_space());
        let failed = Window::builder()
            .size(640, 480)
            .surface_color(requested.clone())
            .build(&context);
        assert!(matches!(
            failed,
            Err(error) if matches!(error.kind(), VMNLErrorKind::SurfaceColorUnavailable { requested: actual } if *actual == requested)
        ));
        existing.render().submit()?;
        assert_eq!(existing.surface_color_info().pair(), selected);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display. Injects a changed surface format report."]
    fn recreation_reports_lost_color_pair_and_resumes_when_it_returns() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let original = Arc::clone(&window.inner.handle.swapchain);
        let selection = window.surface_color_info().clone();
        let pair = selection.pair();
        let other_format = if pair.format() == ColorFormat::B8G8R8A8_SRGB {
            ColorFormat::B8G8R8A8_UNORM
        } else {
            ColorFormat::B8G8R8A8_SRGB
        };
        let alternative = SurfaceColorPair::new(other_format, pair.color_space());

        let result = window.inner.recreate_swapchain_with(
            VMNLWindow::get_framebuffer_size,
            |_| Ok(vec![alternative]),
            VMNLWindow::current_present_modes,
            VMNLWindow::build_swapchain_framebuffers,
        );
        assert!(matches!(
            result,
            Err(error) if matches!(error.kind(), VMNLErrorKind::SurfaceColorPairLost { pair: lost } if *lost == pair)
        ));
        assert!(Arc::ptr_eq(&original, &window.inner.handle.swapchain));
        assert!(window.inner.state.swapchain_recreation_requested);
        assert_eq!(window.surface_color_info(), &selection);

        window.render().submit()?;
        assert!(!Arc::ptr_eq(&original, &window.inner.handle.swapchain));
        assert_eq!(window.surface_color_info(), &selection);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display. Injects the zero extent of a minimized window."]
    fn zero_framebuffer_extent_defers_recreation_until_rendering_resumes() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let original = Arc::clone(&window.inner.handle.swapchain);
        let selection = window.surface_color_info().clone();
        let mut queried_surface = false;

        let result = window.inner.recreate_swapchain_with(
            |_| (0, 0),
            |window| {
                queried_surface = true;
                window.surface_color_pairs()
            },
            VMNLWindow::current_present_modes,
            VMNLWindow::build_swapchain_framebuffers,
        );
        assert!(matches!(
            result,
            Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfDate)
        ));
        assert!(!queried_surface);
        assert!(Arc::ptr_eq(&original, &window.inner.handle.swapchain));
        assert!(window.inner.state.swapchain_recreation_requested);

        window.render().submit()?;
        assert!(!Arc::ptr_eq(&original, &window.inner.handle.swapchain));
        assert_eq!(window.surface_color_info(), &selection);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display. Injects surface loss during the format query."]
    fn recreation_reports_surface_loss_without_invalidating_the_context() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let original = Arc::clone(&window.inner.handle.swapchain);
        let selection = window.surface_color_info().clone();

        let result = window.inner.recreate_swapchain_with(
            VMNLWindow::get_framebuffer_size,
            |_| {
                Err(surface_color_query_error(
                    vk::Result::ERROR_SURFACE_LOST_KHR,
                ))
            },
            VMNLWindow::current_present_modes,
            VMNLWindow::build_swapchain_framebuffers,
        );
        assert!(matches!(
            result,
            Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanSurfaceLost)
        ));
        assert!(Arc::ptr_eq(&original, &window.inner.handle.swapchain));
        assert_eq!(window.surface_color_info(), &selection);
        drop(original);
        drop(window);

        let mut replacement = Window::builder().size(640, 480).build(&context)?;
        replacement.render().submit()
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display to obtain surface capabilities."]
    fn recreation_adapts_to_changed_surface_limits_and_preserves_color_pair() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let window = Window::builder().size(640, 480).build(&context)?;
        let swapchain = &window.inner.handle.swapchain;
        let mut capabilities = window
            .device()
            .physical_device()
            .surface_capabilities(swapchain.surface(), SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSwapchainCreationFailed))?;
        let mut info = swapchain.create_info();
        let color_pair = (info.image_format, info.image_color_space);
        let present_mode = info.present_mode;
        info.min_image_count = 2;
        info.image_extent = [640, 480];
        capabilities.min_image_count = 3;
        capabilities.max_image_count = Some(4);
        capabilities.current_extent = Some([640, 480]);

        assert!(update_surface_options(
            &mut info,
            [640, 480],
            &capabilities,
            SwapchainConfig::default()
        )?);
        assert_eq!(info.min_image_count, 3);
        assert_eq!((info.image_format, info.image_color_space), color_pair);
        assert_eq!(info.present_mode, present_mode);
        assert!(!update_surface_options(
            &mut info,
            [640, 480],
            &capabilities,
            SwapchainConfig::default()
        )?);

        capabilities.min_image_count = 2;
        capabilities.max_image_count = None;
        assert!(!update_surface_options(
            &mut info,
            [640, 480],
            &capabilities,
            SwapchainConfig::default()
        )?);
        assert_eq!(info.min_image_count, 3);

        capabilities.min_image_count = 1;
        capabilities.max_image_count = Some(1);
        capabilities.current_extent = None;
        capabilities.min_image_extent = [320, 240];
        capabilities.max_image_extent = [800, 600];
        capabilities.current_transform = SurfaceTransform::Rotate90;
        capabilities.supported_composite_alpha = CompositeAlphas::PRE_MULTIPLIED;
        assert!(update_surface_options(
            &mut info,
            [200, 900],
            &capabilities,
            SwapchainConfig::default()
        )?);
        assert_eq!(info.image_extent, [320, 600]);
        assert_eq!(info.min_image_count, 1);
        assert_eq!(info.pre_transform, SurfaceTransform::Rotate90);
        assert_eq!(info.composite_alpha, CompositeAlpha::PreMultiplied);
        assert_eq!((info.image_format, info.image_color_space), color_pair);
        assert_eq!(info.present_mode, present_mode);

        capabilities.current_extent = Some([0, 480]);
        assert!(matches!(
            update_surface_options(&mut info, [640, 480], &capabilities, SwapchainConfig::default()),
            Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfDate)
        ));
        assert_eq!(info.image_extent, [320, 600]);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn framebuffer_failure_keeps_the_replacement_for_the_next_submit() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let before = Arc::clone(&window.inner.handle.swapchain);
        let pair = window.surface_color_info().pair();
        let result = window.inner.recreate_swapchain_with(
            VMNLWindow::get_framebuffer_size,
            VMNLWindow::surface_color_pairs,
            VMNLWindow::current_present_modes,
            |_, _| {
                Err(VMNLError::new(
                    VMNLErrorKind::VulkanFramebufferCreationFailed,
                ))
            },
        );
        assert!(
            matches!(result, Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanFramebufferCreationFailed))
        );
        let replacement = Arc::clone(&window.inner.handle.swapchain);
        assert!(!Arc::ptr_eq(&before, &replacement));
        assert!(matches!(
            window.inner.handle.swapchain_replacement,
            SwapchainReplacement::PendingFramebuffers(_)
        ));
        window.render().submit()?;
        assert!(Arc::ptr_eq(&replacement, &window.inner.handle.swapchain));
        assert!(matches!(
            window.inner.handle.swapchain_replacement,
            SwapchainReplacement::Ready
        ));
        assert_eq!(window.surface_color_info().pair(), pair);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display with a non-FIFO present mode."]
    fn framebuffer_retry_installs_a_changed_present_mode() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        window.render().submit()?;
        let modes = window.inner.current_present_modes()?;
        let Some(preferred) = modes
            .into_iter()
            .filter_map(PresentMode::from_vk)
            .find(|mode| *mode != PresentMode::Fifo)
        else {
            log::warn!("No non-FIFO mode available; changed-mode retry not exercised");
            return Ok(());
        };
        window.inner.config.swapchain_info.present_request =
            PresentModeRequest::Preferred(preferred);
        let result = window.inner.recreate_swapchain_with(
            VMNLWindow::get_framebuffer_size,
            VMNLWindow::surface_color_pairs,
            |_| Ok(vec![VkPresentMode::Fifo]),
            |_, _| {
                Err(VMNLError::new(
                    VMNLErrorKind::VulkanFramebufferCreationFailed,
                ))
            },
        );
        assert!(
            matches!(result, Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanFramebufferCreationFailed))
        );
        let pending = Arc::clone(&window.inner.handle.swapchain);
        assert_eq!(pending.present_mode(), VkPresentMode::Fifo);
        assert!(matches!(
            window.inner.handle.swapchain_replacement,
            SwapchainReplacement::PendingFramebuffers(_)
        ));

        // Only the mode inventory changes: the pending surface options remain valid.
        let capabilities = window
            .device()
            .physical_device()
            .surface_capabilities(pending.surface(), SurfaceInfo::default())
            .map_err(|error| surface_error(&error, VMNLErrorKind::VulkanSwapchainCreationFailed))?;
        assert!(!update_surface_options(
            &mut pending.create_info(),
            window.inner.get_framebuffer_size().into(),
            &capabilities,
            window.swapchain_info().requested(),
        )?);
        window.render().submit()?;
        assert!(!Arc::ptr_eq(&pending, &window.inner.handle.swapchain));
        assert_eq!(window.swapchain_info().present_mode(), preferred);
        assert!(!window.swapchain_info().used_present_fallback());
        assert!(matches!(
            window.inner.handle.swapchain_replacement,
            SwapchainReplacement::Ready
        ));
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn surface_color_inventory_support_matches_exact_selection_for_extended_spaces(
    ) -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let window = Window::builder().size(640, 480).build(&context)?;
        for pair in window.surface_color_pairs()? {
            if pair.color_space() == SurfaceColorSpace::SRGB_NON_LINEAR
                || !window.is_surface_color_pair_selectable(pair)?
            {
                continue;
            }
            let mut exact = Window::builder()
                .size(640, 480)
                .surface_color(crate::SurfaceColorConfig::exact(
                    pair.format(),
                    pair.color_space(),
                ))
                .build(&context)?;
            assert_eq!(exact.surface_color_info().pair(), pair);
            exact.render().submit()?;
            log::debug!("Selected {} / {}", pair.format(), pair.color_space());
            return Ok(());
        }
        log::debug!("No selectable extended color space reported on this surface");
        Ok(())
    }
}
