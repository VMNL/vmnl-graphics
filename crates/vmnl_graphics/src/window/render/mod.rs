// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Draw submodule for handling rendering operations in the VMNL application.
//!
//! This module provides functionality to build command buffers, manage frame synchronization,
//! and execute draw calls using Vulkan through the Vulkano library.

mod acquire;
mod command_buffer;
mod sync;

use crate::d2::{Draw2D, RenderItem2D, TexturedDraw};
use crate::raw::{PendingFrameUniformWrite, RenderItemRaw};
use crate::texture::TextureUploadDependency;
use crate::window::{inner::VMNLWindow, RenderMode};
use crate::{VMNLError, VMNLErrorKind, VMNLResult};
use std::sync::Arc;
use vulkano::{
    command_buffer::PrimaryAutoCommandBuffer, pipeline::GraphicsPipeline,
    swapchain::SwapchainAcquireFuture, sync::GpuFuture,
};

pub(crate) enum RenderPassCommand {
    D2 { items: Vec<RenderItem2D> },
    Raw { items: Vec<RenderItemRaw> },
}

fn raw_draw_items(commands: &[RenderPassCommand]) -> impl Iterator<Item = &RenderItemRaw> {
    commands.iter().flat_map(|command| match command {
        RenderPassCommand::Raw { items } => items.as_slice(),
        RenderPassCommand::D2 { .. } => &[],
    })
}

fn draw_2d_items(commands: &[RenderPassCommand]) -> impl Iterator<Item = &Draw2D> {
    commands
        .iter()
        .flat_map(|command| match command {
            RenderPassCommand::D2 { items } => items.as_slice(),
            RenderPassCommand::Raw { .. } => &[],
        })
        .map(|item| &item.draw)
}

fn textured_draw_items(commands: &[RenderPassCommand]) -> impl Iterator<Item = &TexturedDraw> {
    draw_2d_items(commands).filter_map(|draw| match draw {
        Draw2D::Textured(draw) => Some(draw.as_ref()),
        Draw2D::Color(_) => None,
    })
}

fn color_blend_pipelines(
    commands: &[RenderPassCommand],
) -> impl Iterator<Item = &Arc<GraphicsPipeline>> {
    draw_2d_items(commands).filter_map(|draw| match draw {
        Draw2D::Color(draw) => draw.blend_pipeline.as_ref(),
        Draw2D::Textured(_) => None,
    })
}

fn prepare_texture_uploads(
    commands: &[RenderPassCommand],
) -> VMNLResult<Vec<TextureUploadDependency>> {
    let mut dependencies = Vec::new();
    let uploads = raw_draw_items(commands)
        .flat_map(RenderItemRaw::upload_dependencies)
        .chain(textured_draw_items(commands).map(|draw| draw.upload.clone()));
    for dependency in uploads {
        if !dependencies
            .iter()
            .any(|seen| Arc::ptr_eq(seen, &dependency))
        {
            dependency.check_for_failure()?;
            dependencies.push(dependency);
        }
    }
    Ok(dependencies)
}

impl VMNLWindow {
    /// Submits the pending 2D and raw passes for this window.
    ///
    /// Frame-uniform writes apply to the acquired image before recording. The caller handles
    /// presentation errors without assuming that queued work was canceled.
    pub(crate) fn render_commands(
        &mut self,
        mode: RenderMode,
        commands: &[RenderPassCommand],
        frame_uniform_writes: Vec<PendingFrameUniformWrite<'_>>,
    ) -> VMNLResult<()> {
        match mode {
            RenderMode::PerObject | RenderMode::Batched => {
                self.render_per_object(commands, frame_uniform_writes)
            }
        }
    }

    fn render_per_object(
        &mut self,
        commands: &[RenderPassCommand],
        frame_uniform_writes: Vec<PendingFrameUniformWrite<'_>>,
    ) -> VMNLResult<()> {
        let upload_dependencies = prepare_texture_uploads(commands)?;
        if self.state.swapchain_recreation_requested {
            self.recreate_swapchain()?;
        }
        let mut raw_draw_states = self.preflight_frame(commands, &frame_uniform_writes)?;
        self.begin_frame();
        let (image_index, suboptimal, acquire_future): (u32, bool, SwapchainAcquireFuture) =
            match Self::acquire_next_image_from_swapchain(&self.handle.swapchain, None) {
                Ok(acquisition) => acquisition,
                Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfDate) => {
                    self.recreate_swapchain()?;
                    raw_draw_states = self.preflight_frame(commands, &frame_uniform_writes)?;
                    Self::acquire_next_image_from_swapchain(&self.handle.swapchain, None)?
                }
                Err(error) => return Err(error),
            };
        if suboptimal {
            log::warn!(
                "{}",
                VMNLError::new(VMNLErrorKind::VulkanOutOfDate).report()
            );
            self.state.swapchain_recreation_requested = true;
        }
        let framebuffer_index: usize = usize::try_from(image_index)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?;
        if let Some(completion) = self
            .handle
            .depth_frame_completions
            .get_mut(framebuffer_index)
            .and_then(Option::take)
        {
            // Swapchain acquisition tracks only the color image. Unlock this image's
            // previous depth use before recording/submitting another exclusive use.
            completion
                .wait(None)
                .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?;
        }
        for write in frame_uniform_writes {
            write.write(framebuffer_index)?;
        }

        let command_buffer: Arc<PrimaryAutoCommandBuffer> =
            self.build_command_buffer(image_index, commands, raw_draw_states)?;
        let previous_uploads = &self.handle.previous_frame_uploads;
        // The previous draw on this queue can grant access to its sampled images. Joining
        // the same uploads again gives Vulkano two claims to exclusive image access.
        // Vulkano can stop its access check at a command buffer that omits the image,
        // so keep the explicit upload dependency after a frame that did not sample it.
        let new_uploads = upload_dependencies.iter().filter(|upload| {
            !previous_uploads
                .iter()
                .any(|previous| std::ptr::eq(previous.as_ptr(), Arc::as_ptr(upload)))
        });
        let frame_sync = Self::frame_sync(
            &mut self.handle.previous_frame_end,
            acquire_future,
            command_buffer,
            new_uploads,
            image_index,
            self.handle.vmnl_instance.graphics_queue.clone(),
            self.handle.swapchain.clone(),
        );
        let device = self.handle.vmnl_instance.device.clone();
        let handle = &mut self.handle;
        handle.previous_frame_uploads.clear();
        sync::finalize_frame_sync(
            frame_sync,
            &mut self.state.swapchain_recreation_requested,
            |completion| {
                if let Some(completion) = completion {
                    handle.previous_frame_end = Some(completion.clone().boxed_send_sync());
                    handle
                        .previous_frame_uploads
                        .extend(upload_dependencies.iter().map(Arc::downgrade));
                    if let Some(slot) = handle.depth_frame_completions.get_mut(framebuffer_index) {
                        *slot = Some(completion);
                    }
                } else {
                    handle.previous_frame_end =
                        Some(vulkano::sync::now(device.clone()).boxed_send_sync());
                }
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

    use crate::common::{
        ColorBlendConfig, ColorBlendFactor, ColorBlendOperation, ColorBlendOverrides,
    };
    use crate::raw::{self, Scissor, ScissorPolicy, Viewport, ViewportPolicy};
    use crate::texture::{
        AddressMode, AlphaMode, ColorEncoding, PixelSource, Sampler, SamplerBorderColor,
        SamplerConfig, SamplerCoordinateMode, SamplerLodLimit, Texture2D, TextureComponent,
        TextureComponentMapping, TextureDefaults, TextureFormat, TextureView2D,
        TextureViewInterpretation, UploadWaitOutcome,
    };
    use crate::{Context, DeviceFeature, VMNLError, VMNLErrorKind, VMNLResult, Window};
    use std::sync::Arc;
    use std::time::Duration;
    use vulkano::{
        buffer::{Buffer, BufferCreateInfo, BufferUsage},
        command_buffer::{AutoCommandBufferBuilder, CommandBufferUsage, CopyImageToBufferInfo},
        format::{Format, FormatFeatures},
        image::{
            view::ImageView, Image, ImageCreateFlags, ImageCreateInfo, ImageFormatInfo,
            ImageLayout, ImageTiling, ImageUsage, SampleCounts,
        },
        memory::allocator::{AllocationCreateInfo, MemoryTypeFilter},
        render_pass::{Framebuffer, FramebufferCreateInfo},
        sync::{self, GpuFuture},
    };

    const PENDING_UPLOAD_EXTENT: u32 = 2048;

    #[derive(Clone, Copy)]
    struct BlendPresetCase {
        name: &'static str,
        config: Option<ColorBlendConfig>,
        effective_config: ColorBlendConfig,
        solid_shader: &'static str,
        texture_shader: &'static str,
        expected: [u8; 4],
    }

    #[derive(Clone, Copy)]
    struct BlendReadbackCase<'a> {
        name: &'static str,
        fragment_shader: &'a str,
        config: Option<ColorBlendConfig>,
        effective_config: ColorBlendConfig,
        texture_binding: Option<(&'a Texture2D, &'a Sampler)>,
        expected: [u8; 4],
    }

    const TEXTURED_VERTEX_SHADER: &str = r"
        #version 450
        layout(location = 0) in vec2 position;
        layout(location = 1) in vec2 uv;
        layout(location = 0) out vec2 texture_uv;
        void main() {
            gl_Position = vec4(position, 0.0, 1.0);
            texture_uv = uv;
        }
    ";

    const TEXTURED_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D color_image;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = texture(color_image, texture_uv);
        }
    ";

    const SOLID_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = vec4(1.0, 0.0, 0.0, 0.5);
        }
    ";

    const PREMULTIPLIED_SOLID_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = vec4(0.5, 0.0, 0.0, 0.5);
        }
    ";

    const PREMULTIPLIED_TEXTURE_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D color_image;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            vec4 straight = texture(color_image, texture_uv);
            out_color = vec4(straight.rgb * straight.a, straight.a);
        }
    ";

    const TEXTURED_FRAME_UNIFORM_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D color_image;
        layout(set = 0, binding = 1) uniform Tint { vec4 tint; };
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = texture(color_image, texture_uv) * tint;
        }
    ";

    const TEXTURED_STATIC_UNIFORM_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D color_image;
        layout(set = 0, binding = 1) uniform Tint { vec4 tint; };
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = texture(color_image, texture_uv) * tint;
        }
    ";

    const SOLID_GREEN_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = vec4(0.0, 1.0, 0.0, 1.0);
        }
    ";

    const UNIFORM_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform Tint { vec4 tint; };
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = tint;
        }
    ";

    const SEPARATE_TEXTURE_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D color_image;
        layout(set = 1, binding = 0) uniform sampler nearest_sampler;
        layout(set = 2, binding = 0) uniform sampler linear_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        vec4 sample_with(texture2D image, sampler state, vec2 coordinates) {
            return texture(sampler2D(image, state), coordinates);
        }
        void main() {
            vec4 nearest = sample_with(color_image, nearest_sampler, texture_uv);
            vec4 linear = textureLod(
                sampler2D(color_image, linear_sampler), texture_uv, 0.0);
            out_color = vec4(nearest.r, linear.g, nearest.b, 1.0);
        }
    ";

    const SEPARATE_TEXEL_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D color_image;
        layout(set = 1, binding = 0) uniform sampler image_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = textureLod(
                sampler2D(color_image, image_sampler), texture_uv, 0.0);
        }
    ";

    const SEPARATE_NORMALIZED_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D color_image;
        layout(set = 1, binding = 0) uniform sampler image_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = texture(sampler2D(color_image, image_sampler), texture_uv);
        }
    ";

    const COMBINED_DEPTH_GATHER_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2DShadow shadow_image;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = textureGather(shadow_image, texture_uv, 0.5);
        }
    ";

    const SEPARATE_DEPTH_GATHER_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D shadow_image;
        layout(set = 1, binding = 0) uniform samplerShadow shadow_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        vec4 gather_shadow(texture2D image, samplerShadow state, vec2 uv) {
            return textureGather(sampler2DShadow(image, state), uv, 0.5);
        }
        void main() {
            out_color = gather_shadow(shadow_image, shadow_sampler, texture_uv);
        }
    ";

    const SEPARATE_IMPLICIT_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D color_image;
        layout(set = 1, binding = 0) uniform sampler image_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = texture(
                sampler2D(color_image, image_sampler), texture_uv);
        }
    ";

    const SEPARATE_NONZERO_LOD_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform texture2D color_image;
        layout(set = 1, binding = 0) uniform sampler image_sampler;
        layout(location = 0) in vec2 texture_uv;
        layout(location = 0) out vec4 out_color;
        void main() {
            out_color = textureLod(
                sampler2D(color_image, image_sampler), texture_uv, 1.0);
        }
    ";

    const CONFLICTING_VERTEX_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform Transform { vec4 position; } transform;
        void main() { gl_Position = transform.position; }
    ";

    const CONFLICTING_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D image;
        layout(location = 0) out vec4 color;
        void main() { color = texture(image, vec2(0.5)); }
    ";

    const LENGTH_ONE_ARRAY_FRAGMENT_SHADER: &str = r"
        #version 450
        layout(set = 0, binding = 0) uniform sampler2D images[1];
        layout(location = 0) out vec4 color;
        void main() { color = texture(images[0], vec2(0.5)); }
    ";

    #[repr(C)]
    #[derive(Clone, Copy, raw::Vertex, raw::Pod, raw::Zeroable)]
    struct TexturedVertex {
        #[format(R32G32_SFLOAT)]
        position: [f32; 2],
        #[format(R32G32_SFLOAT)]
        uv: [f32; 2],
    }

    #[repr(C)]
    #[derive(Clone, Copy, raw::Pod, raw::Zeroable)]
    struct TextureTint {
        tint: [f32; 4],
    }

    fn textured_quad() -> [TexturedVertex; 6] {
        [
            TexturedVertex {
                position: [-1.0, -1.0],
                uv: [0.0, 0.0],
            },
            TexturedVertex {
                position: [1.0, -1.0],
                uv: [1.0, 0.0],
            },
            TexturedVertex {
                position: [1.0, 1.0],
                uv: [1.0, 1.0],
            },
            TexturedVertex {
                position: [-1.0, -1.0],
                uv: [0.0, 0.0],
            },
            TexturedVertex {
                position: [1.0, 1.0],
                uv: [1.0, 1.0],
            },
            TexturedVertex {
                position: [-1.0, 1.0],
                uv: [0.0, 1.0],
            },
        ]
    }

    fn textured_quad_at_uv(uv: [f32; 2]) -> [TexturedVertex; 6] {
        let mut vertices = textured_quad();
        for vertex in &mut vertices {
            vertex.uv = uv;
        }
        vertices
    }

    fn assert_invalid_state<T>(result: VMNLResult<T>, expected: &str) {
        let Err(error) = result else {
            panic!("expected InvalidState: {expected}");
        };
        match error.kind() {
            VMNLErrorKind::InvalidState(message) if message == expected => {}
            kind => panic!("expected InvalidState({expected:?}), received {kind:?}"),
        }
    }

    fn assert_invalid_state_contains<T>(result: VMNLResult<T>, expected: &str) {
        let Err(error) = result else {
            panic!("expected InvalidState containing {expected:?}");
        };
        match error.kind() {
            VMNLErrorKind::InvalidState(message) if message.contains(expected) => {}
            kind => panic!("expected InvalidState containing {expected:?}, received {kind:?}"),
        }
    }

    fn raw_texture_pipeline(
        window: &Window,
        fragment_shader: &str,
    ) -> VMNLResult<raw::Pipeline<TexturedVertex>> {
        raw_texture_pipeline_at(window, fragment_shader, [0.0, 0.0], [0, 0])
    }

    fn raw_texture_pipeline_at(
        window: &Window,
        fragment_shader: &str,
        viewport_offset: [f32; 2],
        scissor_offset: [u32; 2],
    ) -> VMNLResult<raw::Pipeline<TexturedVertex>> {
        raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(fragment_shader.into()))
            .topology(raw::PrimitiveTopology::TriangleList)
            .viewport(ViewportPolicy::Fixed(Viewport {
                offset: viewport_offset,
                extent: [2.0, 2.0],
                depth_range: [0.0, 1.0],
            }))
            .scissor(ScissorPolicy::Fixed(Scissor {
                offset: scissor_offset,
                extent: [2, 2],
            }))
            .build(window)
    }

    fn raw_blend_pipeline(
        window: &Window,
        fragment_shader: &str,
        config: Option<crate::common::ColorBlendConfig>,
    ) -> VMNLResult<raw::Pipeline<TexturedVertex>> {
        let spec = raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(fragment_shader.into()))
            .topology(raw::PrimitiveTopology::TriangleList)
            .viewport(ViewportPolicy::Fixed(Viewport {
                offset: [0.0, 0.0],
                extent: [2.0, 2.0],
                depth_range: [0.0, 1.0],
            }))
            .scissor(ScissorPolicy::Fixed(Scissor {
                offset: [0, 0],
                extent: [2, 2],
            }));
        match config {
            Some(config) => spec.color_blend(config).build(window),
            None => spec.blend_mode(raw::BlendMode::Alpha).build(window),
        }
    }

    fn assert_raw_blend_output(
        window: &mut Window,
        context: &Context,
        target: &Arc<Image>,
        row_stride: usize,
        geometry: &raw::Geometry<TexturedVertex>,
        case: BlendReadbackCase<'_>,
    ) -> VMNLResult<()> {
        let pipeline = raw_blend_pipeline(window, case.fragment_shader, case.config)?;
        assert_eq!(
            pipeline.color_blend_config_value(),
            case.effective_config,
            "effective {} config",
            case.name
        );
        let builder = raw::Resources::builder(&pipeline);
        let resources = match case.texture_binding {
            Some((texture, sampler)) => builder.sampled_texture(0, 0, texture, sampler),
            None => builder,
        }
        .build(context)?;
        window
            .render()
            .draw_raw_2d_with(&pipeline, &resources, [geometry])
            .submit()?;
        let readback = readback_first_2x2(window, target.clone());
        assert_first_2x2_color(&readback, row_stride, case.expected);
        Ok(())
    }

    fn raw_blend_preset_cases() -> [BlendPresetCase; 4] {
        let legacy = ColorBlendConfig::straight_alpha().with_alpha_blend(
            ColorBlendFactor::SourceAlpha,
            ColorBlendFactor::OneMinusSourceAlpha,
            ColorBlendOperation::Add,
        );
        [
            BlendPresetCase {
                name: "opaque",
                config: Some(ColorBlendConfig::opaque()),
                effective_config: ColorBlendConfig::opaque(),
                solid_shader: SOLID_FRAGMENT_SHADER,
                texture_shader: TEXTURED_FRAGMENT_SHADER,
                expected: [255, 0, 0, 128],
            },
            BlendPresetCase {
                name: "straight-alpha",
                config: Some(ColorBlendConfig::straight_alpha()),
                effective_config: ColorBlendConfig::straight_alpha(),
                solid_shader: SOLID_FRAGMENT_SHADER,
                texture_shader: TEXTURED_FRAGMENT_SHADER,
                expected: [128, 0, 0, 128],
            },
            BlendPresetCase {
                name: "premultiplied-alpha",
                config: Some(ColorBlendConfig::premultiplied_alpha()),
                effective_config: ColorBlendConfig::premultiplied_alpha(),
                solid_shader: PREMULTIPLIED_SOLID_FRAGMENT_SHADER,
                texture_shader: PREMULTIPLIED_TEXTURE_FRAGMENT_SHADER,
                expected: [128, 0, 0, 128],
            },
            BlendPresetCase {
                name: "legacy-alpha",
                config: None,
                effective_config: legacy,
                solid_shader: SOLID_FRAGMENT_SHADER,
                texture_shader: TEXTURED_FRAGMENT_SHADER,
                expected: [128, 0, 0, 64],
            },
        ]
    }

    fn raw_test_texture(context: &Context) -> VMNLResult<Texture2D> {
        let pixels = [
            255, 0, 0, 255, 0, 255, 0, 255, // top row: red, green
            0, 0, 255, 255, 255, 255, 255, 255, // bottom row: blue, white
        ];
        Texture2D::from_pixels(
            context,
            PixelSource::new(2, 2, TextureFormat::Rgba8Unorm, &pixels)?,
        )
        .build()
    }

    fn assert_foreign_texture_context_is_rejected(
        context: &Context,
        pipeline: &raw::Pipeline<TexturedVertex>,
    ) -> VMNLResult<()> {
        let foreign_context = Context::new()?;
        let foreign_texture = raw_test_texture(&foreign_context)?;
        let foreign_sampler = Sampler::builder(&foreign_context)
            .config(SamplerConfig::nearest())
            .build()?;
        assert_invalid_state_contains(
            raw::Resources::builder(pipeline)
                .sampled_texture(0, 0, &foreign_texture, &foreign_sampler)
                .build(context),
            "must belong to this context",
        );
        Ok(())
    }

    fn assert_raw_pipeline_layout_rejections(window: &Window) {
        assert_invalid_state_contains(
            raw::Pipeline::<TexturedVertex>::builder()
                .vertex_shader(raw::ShaderSource::Src(CONFLICTING_VERTEX_SHADER.into()))
                .fragment_shader(raw::ShaderSource::Src(CONFLICTING_FRAGMENT_SHADER.into()))
                .build(window),
            "conflict at set 0 binding 0",
        );
        assert_invalid_state_contains(
            raw::Pipeline::<TexturedVertex>::builder()
                .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
                .fragment_shader(raw::ShaderSource::Src(
                    LENGTH_ONE_ARRAY_FRAGMENT_SHADER.into(),
                ))
                .build(window),
            "set 0 binding 0 descriptor arrays are not supported yet",
        );
    }

    fn install_rgba8_readback_target(window: &mut Window) -> Option<Arc<Image>> {
        install_color_readback_target(window, Format::R8G8B8A8_UNORM)
    }

    fn install_color_readback_target(window: &mut Window, format: Format) -> Option<Arc<Image>> {
        let device = window.device();
        let usage = ImageUsage::COLOR_ATTACHMENT | ImageUsage::TRANSFER_SRC;
        let properties = device
            .physical_device()
            .image_format_properties(ImageFormatInfo {
                format,
                usage,
                ..Default::default()
            })
            .ok()
            .flatten()?;
        let extent = window.inner.handle.swapchain.image_extent();
        if extent[0] > properties.max_extent[0]
            || extent[1] > properties.max_extent[1]
            || !properties.sample_counts.contains(SampleCounts::SAMPLE_1)
        {
            return None;
        }
        let render_pass = vulkano::single_pass_renderpass!(
            device.clone(),
            attachments: {
                color: {
                    format: format,
                    samples: 1,
                    load_op: Clear,
                    store_op: Store,
                    final_layout: ImageLayout::TransferSrcOptimal,
                },
            },
            pass: {
                color: [color],
                depth_stencil: {},
            },
        )
        .expect("RGBA8 readback render pass should be supported");
        let image = Image::new(
            window.memory_allocator(),
            ImageCreateInfo {
                format,
                extent: [extent[0], extent[1], 1],
                usage,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .expect("RGBA8 readback image should allocate");
        let image_view = ImageView::new_default(image.clone())
            .expect("RGBA8 readback image view should allocate");
        let framebuffer = Framebuffer::new(
            render_pass.clone(),
            FramebufferCreateInfo {
                attachments: vec![image_view],
                extent,
                layers: 1,
                ..Default::default()
            },
        )
        .expect("RGBA8 readback framebuffer should allocate");

        window.inner.handle.render_pass = render_pass.clone();
        let swapchain_image_count = usize::try_from(window.inner.handle.swapchain.image_count())
            .expect("swapchain image count should fit usize");
        window.inner.handle.framebuffers = vec![framebuffer; swapchain_image_count];
        window.inner.config.render_target_info =
            crate::RenderTargetInfo::from_render_pass(&render_pass)
                .expect("readback render target properties should resolve");
        Some(image)
    }

    fn managed_color_readback_target(
        context: &Context,
    ) -> VMNLResult<Option<(Window, Arc<Image>)>> {
        use crate::{ColorFormat, SurfaceColorConfig, SurfaceColorPair, SurfaceColorSpace};

        let space = SurfaceColorSpace::SRGB_NON_LINEAR;
        let request = SurfaceColorConfig::prefer([
            SurfaceColorPair::new(ColorFormat::R8G8B8A8_SRGB, space),
            SurfaceColorPair::new(ColorFormat::B8G8R8A8_SRGB, space),
        ])?;
        let mut window = match Window::builder()
            .size(640, 480)
            .set_clear_color([0, 0, 0, 0])
            .surface_color(request)
            .build(context)
        {
            Err(error) if matches!(error.kind(), VMNLErrorKind::SurfaceColorUnavailable { .. }) => {
                log::info!("no RGBA8/BGRA8 nonlinear sRGB surface pair; skipped");
                return Ok(None);
            }
            result => result?,
        };
        let format = window.inner.handle.swapchain.image_format();
        let Some(image) = install_color_readback_target(&mut window, format) else {
            log::info!("the selected sRGB format does not support color and transfer; skipped");
            return Ok(None);
        };
        Ok(Some((window, image)))
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_shapes_apply_explicit_color_blend_and_preserve_defaults() -> VMNLResult<()> {
        use crate::d2::{Drawable2D, Shape};

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let pixels = [255, 255, 255, 128];
        let source = PixelSource::new(1, 1, TextureFormat::Rgba8Srgb, &pixels)?
            .with_alpha_mode(AlphaMode::Straight);
        let texture = Texture2D::from_pixels(&context, source).build()?;
        let color_default = Shape::rect(1.0, 1.0).color(pixels).build(&context)?;
        let mut color_explicit = Shape::rect(1.0, 1.0)
            .position(1.0, 0.0)
            .color(pixels)
            .build(&context)?;
        let textured_default = Shape::rect(1.0, 1.0)
            .position(0.0, 1.0)
            .textured_from_texture(&texture)?
            .build(&window)?;
        let blend = ColorBlendConfig::straight_alpha()
            .with_color_blend(
                ColorBlendFactor::ConstantColor,
                ColorBlendFactor::Zero,
                ColorBlendOperation::Add,
            )
            .with_blend_constants([0.25; 4]);
        color_explicit.set_color_blend(&window, blend)?;
        let textured_explicit = Shape::rect(1.0, 1.0)
            .position(1.0, 1.0)
            .textured_from_texture(&texture)?
            .color_blend(blend)
            .build(&window)?;
        assert_eq!(
            color_default.color_blend_config(),
            ColorBlendConfig::legacy_alpha()
        );
        assert_eq!(
            textured_default.color_blend_config(),
            ColorBlendConfig::straight_alpha()
        );
        assert_eq!(color_explicit.color_blend_config(), blend);
        assert_eq!(textured_explicit.color_blend_config(), blend);

        window
            .render()
            .draw2d::<dyn Drawable2D, 4>([
                &color_default,
                &color_explicit,
                &textured_default,
                &textured_explicit,
            ])
            .submit()?;
        let row = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize")
            * 4;
        let format = target.format();
        let readback = readback_first_2x2(&mut window, target);
        // On a transparent target, the legacy alpha is As². Source-over keeps As.
        // The explicit blend writes quarter-intensity linear RGB (about 137 in sRGB).
        for (offset, expected) in [
            (0, [188, 188, 188, 64]),
            (4, [137, 137, 137, 128]),
            (row, [188, 188, 188, 128]),
            (row + 4, [137, 137, 137, 128]),
        ] {
            let actual = &readback[offset..offset + 4];
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(value, expected)| value.abs_diff(expected) <= 2),
                "expected {expected:?} within two codes at byte {offset}, got {actual:?}",
            );
        }

        let mut other_window = Window::builder().build(&context)?;
        assert_invalid_state_contains(
            other_window.render().draw2d([&color_explicit]).submit(),
            "shape with explicit color blend must be drawn on its originating window",
        );
        color_explicit.clear_color_blend();
        assert_eq!(
            color_explicit.color_blend_config(),
            ColorBlendConfig::legacy_alpha()
        );
        other_window.render().draw2d([&color_explicit]).submit()?;
        log::info!("verified automatic and explicit 2D blends on {format:?}");
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_indexed_textures_apply_linear_modulation_and_blending() -> VMNLResult<()> {
        use crate::common::Rgba;
        use crate::d2::{Drawable2D, Shape, TexturedVertex2D, Vector2f};

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let format = target.format();
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let textured_cell = |left: f32, top: f32, pixels: [u8; 4], alpha, tint: Rgba| {
            let source =
                PixelSource::new(1, 1, TextureFormat::Rgba8Srgb, &pixels)?.with_alpha_mode(alpha);
            let texture = Texture2D::from_pixels(&context, source).build()?;
            let vertex = |x, y, uv| TexturedVertex2D {
                position: Vector2f { x, y },
                color: Rgba::WHITE,
                uv,
            };
            Shape::indexed_textured(
                [
                    vertex(left, top, [0.0, 0.0]),
                    vertex(left + 1.0, top, [1.0, 0.0]),
                    vertex(left, top + 1.0, [0.0, 1.0]),
                    vertex(left + 1.0, top + 1.0, [1.0, 1.0]),
                ],
                [0, 1, 2, 2, 1, 3],
                &texture.view(),
            )
            .sampler(&sampler)
            .tint(tint)
            .build(&window)
        };
        let tinted = Rgba::new(128, 128, 128, 128);
        let round_trip = textured_cell(
            0.0,
            0.0,
            [128, 128, 128, 255],
            AlphaMode::Straight,
            Rgba::WHITE,
        )?;
        let straight = textured_cell(1.0, 0.0, [255, 255, 255, 128], AlphaMode::Straight, tinted)?;
        let premultiplied = textured_cell(
            0.0,
            1.0,
            [188, 188, 188, 128],
            AlphaMode::Premultiplied,
            tinted,
        )?;
        let opaque = textured_cell(1.0, 1.0, [255; 4], AlphaMode::Opaque, tinted)?;
        let color_only = Shape::rect(4.0, 4.0).position(8.0, 8.0).build(&context)?;

        window
            .render()
            .draw2d::<dyn Drawable2D, 6>([
                &color_only,
                &round_trip,
                &straight,
                &premultiplied,
                &opaque,
                &color_only,
            ])
            .submit()?;
        let row = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize")
            * 4;
        let readback = readback_first_2x2(&mut window, target);
        for (index, expected) in [
            (0, [128, 128, 128, 255]),
            (4, [99, 99, 99, 64]),
            (row, [99, 99, 99, 64]),
            (row + 4, [137, 137, 137, 128]),
        ] {
            let actual = &readback[index..index + 4];
            assert!(
                actual.iter().zip(expected).all(|(channel, value)| channel.abs_diff(value) <= 2),
                "expected {expected:?} within two codes for {format:?} at byte {index}, got {actual:?}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_indexed_textures_sample_full_view_and_transformed_region() -> VMNLResult<()> {
        use crate::common::Rgba;
        use crate::d2::{Shape, TexturedVertex2D, UvTransform, Vector2f};
        use crate::texture::PixelRect;

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let colors = [
            [255, 0, 0, 255],
            [255, 255, 0, 255],
            [0, 255, 0, 255],
            [255, 0, 255, 255],
            [0, 0, 255, 255],
            [255, 0, 0, 255],
            [255, 255, 0, 255],
            [0, 255, 255, 255],
        ];
        let pixels = colors.concat();
        let source = PixelSource::new(4, 2, TextureFormat::Rgba8Srgb, &pixels)?
            .with_alpha_mode(AlphaMode::Opaque);
        let texture = Texture2D::from_pixels(&context, source).build()?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let quad = |left, u| {
            [[0.0, 0.0], [1.0, 0.0], [0.0, 2.0], [1.0, 2.0]].map(|[x, y]| TexturedVertex2D {
                position: Vector2f { x: left + x, y },
                color: Rgba::WHITE,
                uv: [u, y / 2.0],
            })
        };
        let indices = [0, 1, 2, 2, 1, 3];

        let full = Shape::indexed_textured(quad(0.0, 0.125), indices, &texture.view())
            .sampler(&sampler)
            .build(&window)?;
        assert_eq!(full.requested_texture_region(), None);
        assert_eq!(full.texture_region(), PixelRect::new(0, 0, 4, 2)?);
        assert_eq!(full.uv_transform(), UvTransform::default());

        // The transformed region maps the two pixel centers to (3.5, 0.5) and (3.5, 1.5)
        // in texels. Both modes should read column 3, top row first.
        let region = PixelRect::new(2, 0, 2, 2)?;
        let transform = UvTransform::new([0.625, 0.0], [0.5, 1.0])?;
        let cropped = |left, sample: &Sampler| {
            Shape::indexed_textured_from_texture(quad(left, 0.25), indices, &texture)
                .sampler(sample)
                .texture_region(region)
                .uv_transform(transform)
                .build(&window)
        };
        let normalized = cropped(1.0, &sampler)?;
        let texel_config = SamplerConfig::nearest()
            .with_coordinate_mode(SamplerCoordinateMode::Texel)
            .with_max_lod(SamplerLodLimit::Value(0.0));
        let texel_sampler = Sampler::builder(&context).config(texel_config).build()?;
        let texel = cropped(2.0, &texel_sampler)?;
        let border_sampler = Sampler::builder(&context)
            .config(
                texel_config
                    .with_address_u(AddressMode::ClampToBorder)
                    .with_border_color(SamplerBorderColor::FloatTransparentBlack),
            )
            .build()?;
        assert_invalid_state_contains(cropped(2.0, &border_sampler), "transparent sampler border");
        for (shape, coordinate_mode) in [
            (&normalized, SamplerCoordinateMode::Normalized),
            (&texel, SamplerCoordinateMode::Texel),
        ] {
            assert!(shape.view().shares_storage_with(&texture));
            assert_eq!(shape.requested_texture_region(), Some(region));
            assert_eq!(shape.texture_region(), region);
            assert_eq!(shape.uv_transform(), transform);
            assert_eq!(shape.sampler_config().coordinate_mode(), coordinate_mode);
        }

        assert_invalid_state_contains(
            Shape::indexed_textured_from_texture(quad(1.0, 0.25), indices, &texture)
                .texture_region(PixelRect::new(3, 0, 2, 2)?)
                .build(&window),
            "pixel rectangle is outside",
        );

        window
            .render()
            .draw2d([&full, &normalized, &texel])
            .submit()?;
        let row = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize")
            * 4;
        let format = target.format();
        let readback = readback_first_2x2(&mut window, target);
        for (offset, expected) in [
            (0, colors[0]),
            (4, colors[3]),
            (8, colors[3]),
            (row, colors[4]),
            (row + 4, colors[7]),
            (row + 8, colors[7]),
        ] {
            assert_srgb_pixel(&readback, format, offset, expected);
        }
        log::info!("verified normalized and texel region readbacks on {format:?}");
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_textured_rectangle_rotates_its_local_uvs() -> VMNLResult<()> {
        use crate::d2::Shape;

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let top_left = [255, 0, 0, 255];
        let top_right = [0, 255, 0, 255];
        let bottom_left = [0, 0, 255, 255];
        let bottom_right = [255, 255, 255, 255];
        let pixels = [top_left, top_right, bottom_left, bottom_right].concat();
        let source = PixelSource::new(2, 2, TextureFormat::Rgba8Srgb, &pixels)?;
        let texture = Texture2D::from_pixels(&context, source).build()?;
        let view = texture.view();
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;

        let upright = Shape::rect(2.0, 4.0)
            .textured(&view)?
            .sampler(&sampler)
            .build(&window)?;
        let turned = Shape::rect(2.0, 4.0)
            .position(7.0, 0.0)
            .rotation(90.0)
            .textured_from_texture(&texture)?
            .sampler(&sampler)
            .build(&window)?;
        window.render().draw2d([&upright, &turned]).submit()?;
        let width = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize");
        let format = target.format();
        let readback = readback_first_2x2(&mut window, target);
        // The second rectangle spans x = 3..7 and y = 0..2 after a clockwise turn.
        for (x, y, expected) in [
            (0, 0, top_left),
            (1, 0, top_right),
            (0, 3, bottom_left),
            (1, 3, bottom_right),
            (3, 0, bottom_left),
            (6, 0, top_left),
            (3, 1, bottom_right),
            (6, 1, top_right),
            (6, 2, [0; 4]),
        ] {
            assert_srgb_pixel(&readback, format, (y * width + x) * 4, expected);
        }
        log::info!("observed clockwise rotation of all four texture colors on {format:?}");
        Ok(())
    }

    fn assert_srgb_pixel(readback: &[u8], format: Format, offset: usize, mut expected: [u8; 4]) {
        if format == Format::B8G8R8A8_SRGB {
            expected.swap(0, 2);
        }
        assert_eq!(
            &readback[offset..offset + 4],
            &expected,
            "pixel at byte {offset} on {format:?}",
        );
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_textured_rounded_shapes_preserve_rotation_and_coverage() -> VMNLResult<()> {
        use crate::d2::{LineCap, Shape};

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let texture = raw_test_texture(&context)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let rounded = Shape::rect(12.0, 8.0)
            .position(32.0, 4.0)
            .rotation(90.0)
            .corner_radius(3.0)
            .textured_from_texture(&texture)?
            .sampler(&sampler)
            .build(&window)?;
        let ring = Shape::circle(6.0)
            .position(52.0, 10.0)
            .width(4.0)
            .textured(&texture.view())?
            .sampler(&sampler)
            .build(&window)?;
        let ellipse = Shape::circle(8.0)
            .ellipse(4.0)
            .position(75.0, 10.0)
            .filled(true)
            .textured_from_texture(&texture)?
            .sampler(&sampler)
            .build(&window)?;
        let sector = Shape::circle(8.0)
            .position(100.0, 10.0)
            .sector(0.0, 90.0)
            .cap(LineCap::Butt)
            .filled(true)
            .textured_from_texture(&texture)?
            .sampler(&sampler)
            .build(&window)?;

        window
            .render()
            .draw2d([&rounded, &ring, &ellipse, &sector])
            .submit()?;
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        let white = [255; 4];
        let clear = [0; 4];
        assert_managed_shape_pixels(
            &mut window,
            target,
            [
                // The rounded rectangle's bounds rotate to x=24..32, y=4..16.
                (26, 7, blue),
                (29, 7, red),
                (26, 12, white),
                (29, 12, green),
                (24, 4, clear),
                // The outline keeps its hole. The ellipse is filled and the sector is a quarter disc.
                (47, 8, red),
                (56, 11, white),
                (52, 10, clear),
                (70, 8, red),
                (79, 11, white),
                (75, 15, clear),
                (101, 4, red),
                (105, 7, white),
                (98, 8, clear),
            ],
        );
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display and a native sRGB target."]
    fn managed_textured_triangles_polygons_and_strokes_preserve_coverage() -> VMNLResult<()> {
        use crate::d2::{LineCap, LineJoin, Shape, Vector2f};

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let Some((mut window, target)) = managed_color_readback_target(&context)? else {
            return Ok(());
        };
        let texture = raw_test_texture(&context)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let view = texture.view();
        let point = |x, y| Vector2f { x, y };
        let triangle = Shape::triangle(point(4.0, 4.0), point(20.0, 4.0), point(4.0, 20.0))
            .textured(&view)?
            .sampler(&sampler)
            .build(&window)?;
        let polygon = Shape::polygon([
            point(28.0, 4.0),
            point(44.0, 4.0),
            point(44.0, 10.0),
            point(34.0, 10.0),
            point(34.0, 20.0),
            point(28.0, 20.0),
        ])
        .textured_from_texture(&texture)?
        .sampler(&sampler)
        .build(&window)?;
        let line = Shape::line(point(54.0, 10.0), point(66.0, 10.0))
            .width(6.0)
            .cap(LineCap::Round)
            .textured_from_texture(&texture)?
            .sampler(&sampler)
            .build(&window)?;
        let polyline = Shape::polyline([point(80.0, 18.0), point(80.0, 6.0), point(94.0, 6.0)])
            .width(4.0)
            .join(LineJoin::Round)
            .textured(&view)?
            .sampler(&sampler)
            .build(&window)?;

        window
            .render()
            .draw2d([&triangle, &polygon, &line, &polyline])
            .submit()?;
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        let white = [255; 4];
        let clear = [0; 4];
        assert_managed_shape_pixels(
            &mut window,
            target,
            [
                (6, 6, red),
                (14, 6, green),
                (6, 14, blue),
                (16, 16, clear),
                (30, 6, red),
                (40, 6, green),
                (30, 14, blue),
                (40, 14, clear),
                (52, 9, red),
                (67, 10, white),
                (50, 9, clear),
                (80, 15, blue),
                (91, 6, green),
                (79, 5, red),
                (89, 14, clear),
            ],
        );
        Ok(())
    }

    fn assert_managed_shape_pixels(
        window: &mut Window,
        target: Arc<Image>,
        samples: impl IntoIterator<Item = (usize, usize, [u8; 4])>,
    ) {
        let width = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize");
        let format = target.format();
        let readback = readback_first_2x2(window, target);
        for (x, y, expected) in samples {
            assert_srgb_pixel(&readback, format, (y * width + x) * 4, expected);
        }
        log::info!("verified shape texture samples on {format:?}");
    }

    fn supports_mutable_rgba8_srgb_view(context: &Context) -> bool {
        let device = &context.inner.device;
        let unorm = Format::R8G8B8A8_UNORM;
        let srgb = Format::R8G8B8A8_SRGB;
        let view_formats = if device.api_version() >= vulkano::Version::V1_2
            || device.enabled_extensions().khr_image_format_list
        {
            vec![unorm, srgb]
        } else {
            Vec::new()
        };
        let Ok(srgb_properties) = context.inner.physical_device.format_properties(srgb) else {
            return false;
        };
        if !srgb_properties
            .optimal_tiling_features
            .contains(FormatFeatures::SAMPLED_IMAGE)
        {
            return false;
        }

        context
            .inner
            .physical_device
            .image_format_properties(ImageFormatInfo {
                flags: ImageCreateFlags::MUTABLE_FORMAT,
                format: unorm,
                view_formats,
                tiling: ImageTiling::Optimal,
                usage: ImageUsage::SAMPLED | ImageUsage::TRANSFER_DST,
                ..Default::default()
            })
            .is_ok_and(|properties| properties.is_some())
    }

    fn install_rgba8_blend_target(window: &mut Window) -> VMNLResult<Option<Arc<Image>>> {
        let Some(target) = install_rgba8_readback_target(window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(None);
        };
        let format_features = window
            .device()
            .physical_device()
            .format_properties(Format::R8G8B8A8_UNORM)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?
            .optimal_tiling_features;
        if !format_features.contains(vulkano::format::FormatFeatures::COLOR_ATTACHMENT_BLEND) {
            log::info!("R8G8B8A8_UNORM blending is unsupported; skipped");
            return Ok(None);
        }
        Ok(Some(target))
    }

    fn readback_first_2x2(window: &mut Window, image: Arc<Image>) -> Vec<u8> {
        let [width, height] = window.inner.handle.swapchain.image_extent();
        let byte_count = usize::try_from(width)
            .expect("width should fit usize")
            .checked_mul(usize::try_from(height).expect("height should fit usize"))
            .and_then(|pixels| pixels.checked_mul(4))
            .expect("readback byte count should fit usize");
        let buffer = Buffer::new_slice::<u8>(
            window.memory_allocator(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_DST,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::HOST_RANDOM_ACCESS,
                ..Default::default()
            },
            u64::try_from(byte_count).expect("readback byte count should fit u64"),
        )
        .expect("readback buffer should allocate");
        let mut command_buffer = AutoCommandBufferBuilder::primary(
            window
                .inner
                .handle
                .vmnl_instance
                .command_buffer_allocator
                .clone(),
            window
                .inner
                .handle
                .vmnl_instance
                .graphics_queue_family_index,
            CommandBufferUsage::OneTimeSubmit,
        )
        .expect("readback command buffer should allocate");
        let mut copy = CopyImageToBufferInfo::image_buffer(image, buffer.clone());
        copy.src_image_layout = ImageLayout::TransferSrcOptimal;
        command_buffer
            .copy_image_to_buffer(copy)
            .expect("readback copy should record");
        let command_buffer = command_buffer
            .build()
            .expect("readback command buffer should build");

        let device = window.device();
        let queue = window.inner.handle.vmnl_instance.graphics_queue.clone();
        window
            .inner
            .handle
            .previous_frame_end
            .take()
            .expect("submitted frame should retain its completion")
            .then_execute(queue, command_buffer)
            .expect("readback should submit")
            .then_signal_fence_and_flush()
            .expect("readback fence should signal")
            .wait(None)
            .expect("readback should complete");
        window.inner.handle.previous_frame_end = Some(sync::now(device).boxed_send_sync());
        window.inner.handle.previous_frame_uploads.clear();

        let pixels = buffer.read().expect("readback buffer should map").to_vec();
        pixels
    }

    fn assert_first_2x2(readback: &[u8], row_stride: usize) {
        let observed = [
            readback[0..4].to_vec(),
            readback[4..8].to_vec(),
            readback[row_stride..row_stride + 4].to_vec(),
            readback[row_stride + 4..row_stride + 8].to_vec(),
        ];
        assert_eq!(
            observed,
            [
                vec![255, 0, 0, 255],
                vec![0, 255, 0, 255],
                vec![0, 0, 255, 255],
                vec![255, 255, 255, 255],
            ],
        );
    }

    fn assert_first_2x2_color(readback: &[u8], row_stride: usize, expected: [u8; 4]) {
        let observed = [
            &readback[0..4],
            &readback[4..8],
            &readback[row_stride..row_stride + 4],
            &readback[row_stride + 4..row_stride + 8],
        ];
        for pixel in observed {
            assert_eq!(pixel, expected);
        }
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn consecutive_raw_frames_reuse_the_same_texture_upload() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let pipeline = raw_texture_pipeline(&window, TEXTURED_FRAGMENT_SHADER)?;
        let geometry = raw::Geometry::builder(textured_quad_at_uv([0.5, 0.5])).build(&context)?;
        let sampler = Sampler::builder(&context).build()?;
        let texture = Texture2D::from_pixels(
            &context,
            PixelSource::new(1, 1, TextureFormat::Rgba8Unorm, &[255, 0, 0, 255])?,
        )
        .build()?;
        let resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;

        // Keep the first frame and upload in Vulkano's access tracking regardless of GPU timing.
        window.inner.handle.skip_frame_cleanup = true;
        for _ in 0..2 {
            window
                .render()
                .draw_raw_2d_with(&pipeline, &resources, [&geometry])
                .submit()?;
        }
        window.render().submit()?;
        window
            .render()
            .draw_raw_2d_with(&pipeline, &resources, [&geometry])
            .submit()
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_sampled_texture_joins_upload_and_reads_rgba8_texels() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };

        let pipeline = raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(TEXTURED_FRAGMENT_SHADER.into()))
            .topology(raw::PrimitiveTopology::TriangleList)
            .viewport(ViewportPolicy::Fixed(Viewport {
                offset: [0.0, 0.0],
                extent: [2.0, 2.0],
                depth_range: [0.0, 1.0],
            }))
            .scissor(ScissorPolicy::Fixed(Scissor {
                offset: [0, 0],
                extent: [2, 2],
            }))
            .build(&window)?;
        let offcenter_pipeline = raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(TEXTURED_FRAGMENT_SHADER.into()))
            .topology(raw::PrimitiveTopology::TriangleList)
            .viewport(ViewportPolicy::Fixed(Viewport {
                offset: [2.0, 0.0],
                extent: [1.0, 1.0],
                depth_range: [0.0, 1.0],
            }))
            .scissor(ScissorPolicy::Fixed(Scissor {
                offset: [2, 0],
                extent: [1, 1],
            }))
            .build(&window)?;
        let pixels = [
            255, 0, 0, 255, 0, 255, 0, 255, // top row: red, green
            0, 0, 255, 255, 255, 255, 255, 255, // bottom row: blue, white
        ];
        let texture = Texture2D::from_pixels(
            &context,
            PixelSource::new(2, 2, TextureFormat::Rgba8Unorm, &pixels)?,
        )
        .build()?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;

        assert_invalid_state(
            raw::Resources::builder(&pipeline).build(&context),
            "raw resources missing set 0 binding 0",
        );
        assert_invalid_state(
            raw::Resources::builder(&pipeline)
                .sampled_texture(0, 0, &texture, &sampler)
                .sampled_texture(0, 0, &texture, &sampler)
                .build(&context),
            "raw resources duplicate binding set 0 binding 0",
        );
        let wrong_type_pipeline = raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(UNIFORM_FRAGMENT_SHADER.into()))
            .build(&window)?;
        assert_invalid_state(
            raw::Resources::builder(&wrong_type_pipeline)
                .sampled_texture(0, 0, &texture, &sampler)
                .build(&context),
            "raw resources set 0 binding 0 resource does not match the pipeline descriptor type",
        );

        let resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;

        assert_foreign_texture_context_is_rejected(&context, &pipeline)?;

        let offcenter_resources = raw::Resources::builder(&offcenter_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;
        let offcenter_geometry =
            raw::Geometry::builder(textured_quad_at_uv([0.375, 0.25])).build(&context)?;
        let row_stride = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize")
            .checked_mul(4)
            .expect("row stride should fit usize");
        for _ in 0..2 {
            window
                .render()
                .draw_raw_2d_with(&pipeline, &resources, [&geometry, &geometry])
                .draw_raw_2d_with(
                    &offcenter_pipeline,
                    &offcenter_resources,
                    [&offcenter_geometry],
                )
                .submit()?;
            let readback = readback_first_2x2(&mut window, target.clone());
            assert_first_2x2(&readback, row_stride);
            // u=0.375 is one quarter between the red and green texel centers.
            // Nearest therefore returns red; Linear would blend the two texels.
            assert_eq!(&readback[8..12], &[255, 0, 0, 255]);
        }

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_failed_upload_rejections_leave_swapchain_available() -> VMNLResult<()> {
        use super::acquire::ACQUIRE_ATTEMPTS;

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let pipeline = raw_texture_pipeline(&window, TEXTURED_FRAME_UNIFORM_FRAGMENT_SHADER)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let tint = TextureTint { tint: [1.0; 4] };
        let uniform = raw::Uniform::builder(tint).build(&context)?;
        let frame_uniform = raw::FrameUniform::builder(tint).build(&window)?;
        let failed = raw_test_texture(&context)?;
        let valid = raw_test_texture(&context)?;
        let failed_static = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &failed, &sampler)
            .uniform(0, 1, &uniform)
            .build(&context)?;
        let failed_dynamic = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &failed, &sampler)
            .frame_uniform(0, 1, &frame_uniform)
            .build(&context)?;
        let valid_resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &valid, &sampler)
            .uniform(0, 1, &uniform)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;

        // Inject the status after Resources construction, without losing the Vulkan device.
        let message = "simulated initial upload failure";
        failed.simulate_initial_upload_failure(message);
        let attempts_before = ACQUIRE_ATTEMPTS.get();
        for resources in [&failed_static, &failed_dynamic] {
            let error = window
                .render()
                .draw_raw_2d_with(&pipeline, resources, [&geometry])
                .submit()
                .expect_err("known upload failure must reject submission");
            assert!(matches!(
                error.kind(),
                VMNLErrorKind::TextureUploadFailed(reason) if reason == message
            ));
            assert_eq!(ACQUIRE_ATTEMPTS.get(), attempts_before);
        }
        let error = failed
            .initial_upload()
            .is_complete()
            .expect_err("the ticket must observe the same failure");
        assert!(matches!(
            error.kind(),
            VMNLErrorKind::TextureUploadFailed(reason) if reason == message
        ));
        window
            .render()
            .draw_raw_2d_with(&pipeline, &valid_resources, [&geometry])
            .submit()?;
        assert!(ACQUIRE_ATTEMPTS.get() > attempts_before);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_pipeline_resolves_blend_defaults_at_build() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let defaults = ColorBlendOverrides::from_config(ColorBlendConfig::straight_alpha());
        let context = Context::builder().raw_color_blend(defaults).build()?;
        let window = Window::builder().build(&context)?;
        let spec = raw::Pipeline::<TexturedVertex>::builder()
            .vertex_shader(raw::ShaderSource::Src(TEXTURED_VERTEX_SHADER.into()))
            .fragment_shader(raw::ShaderSource::Src(SOLID_GREEN_FRAGMENT_SHADER.into()));
        let inherited = spec.clone().build(&window)?;
        assert_eq!(
            inherited.color_blend_config_value(),
            context.raw_color_blend_config()
        );
        let partial = spec
            .clone()
            .color_blend_overrides(ColorBlendOverrides::default().with_blend_enabled(false))
            .build(&window)?;
        assert_eq!(
            partial.color_blend_config_value(),
            ColorBlendConfig::straight_alpha().with_blend_enabled(false)
        );
        let explicit = spec.blend_mode(raw::BlendMode::Opaque).build(&window)?;
        assert_eq!(
            explicit.color_blend_config_value(),
            ColorBlendConfig::opaque()
        );
        assert_eq!(
            inherited.color_blend_config_value(),
            ColorBlendConfig::straight_alpha()
        );
        assert_eq!(context.clone().raw_color_blend_defaults(), defaults);
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_frame_preflight_rejects_resources_from_another_pipeline() -> VMNLResult<()> {
        use super::acquire::ACQUIRE_ATTEMPTS;

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let pipeline = raw_texture_pipeline(&window, TEXTURED_FRAGMENT_SHADER)?;
        let other_pipeline = raw_texture_pipeline(&window, TEXTURED_FRAGMENT_SHADER)?;
        let texture = raw_test_texture(&context)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let wrong_resources = raw::Resources::builder(&other_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;
        let resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;
        let attempts_before = ACQUIRE_ATTEMPTS.get();

        for _ in 0..2 {
            assert_invalid_state_contains(
                window
                    .render()
                    .draw_raw_2d_with(&pipeline, &wrong_resources, [&geometry])
                    .submit(),
                "raw resources must be built for this raw pipeline",
            );
            assert_eq!(ACQUIRE_ATTEMPTS.get(), attempts_before);
        }
        window
            .render()
            .draw_raw_2d_with(&pipeline, &resources, [&geometry])
            .submit()?;
        assert!(ACQUIRE_ATTEMPTS.get() > attempts_before);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_frame_preflight_rejects_stale_frame_uniforms() -> VMNLResult<()> {
        use super::acquire::ACQUIRE_ATTEMPTS;

        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let tint = TextureTint { tint: [1.0; 4] };
        // Simulate a stale FrameUniform without depending on a driver changing its image count.
        let framebuffers = &mut window.inner.handle.framebuffers;
        framebuffers.push(framebuffers[0].clone());
        let stale = raw::FrameUniform::builder(tint).build(&window);
        window.inner.handle.framebuffers.pop();
        let mut stale = stale?;
        let mut valid = raw::FrameUniform::builder(tint).build(&window)?;
        let pipeline = raw_texture_pipeline(&window, TEXTURED_FRAME_UNIFORM_FRAGMENT_SHADER)?;
        let texture = raw_test_texture(&context)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .frame_uniform(0, 1, &valid)
            .build(&context)?;
        let stale_resources = raw::Resources::builder(&pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .frame_uniform(0, 1, &stale)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;
        let attempts_before = ACQUIRE_ATTEMPTS.get();
        let mismatch =
            "raw frame uniform image count is incompatible with current swapchain image count";

        assert_invalid_state_contains(
            window
                .render()
                .draw_raw_2d_with(&pipeline, &stale_resources, [&geometry])
                .submit(),
            mismatch,
        );
        assert_eq!(ACQUIRE_ATTEMPTS.get(), attempts_before);
        assert_invalid_state_contains(
            window
                .render()
                .write_frame_uniform(&mut stale, tint)
                .submit(),
            mismatch,
        );
        assert_eq!(ACQUIRE_ATTEMPTS.get(), attempts_before);
        window
            .render()
            .write_frame_uniform(&mut valid, tint)
            .draw_raw_2d_with(&pipeline, &resources, [&geometry])
            .submit()?;
        assert!(ACQUIRE_ATTEMPTS.get() > attempts_before);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_texture_with_static_uniform_survives_source_drop_before_readback() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let [target_width, target_height] = window.inner.handle.swapchain.image_extent();
        if target_width < 4 || target_height < 2 {
            log::info!("readback target is smaller than the mixed-resource test layout; skipped");
            return Ok(());
        }

        let texture = raw_test_texture(&context)?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let textured_pipeline = raw_texture_pipeline_at(
            &window,
            TEXTURED_STATIC_UNIFORM_FRAGMENT_SHADER,
            [0.0, 0.0],
            [0, 0],
        )?;
        let color_only_pipeline =
            raw_texture_pipeline_at(&window, SOLID_GREEN_FRAGMENT_SHADER, [2.0, 0.0], [2, 0])?;
        let uniform = raw::Uniform::builder(TextureTint {
            tint: [0.5, 0.0, 1.0, 1.0],
        })
        .build(&context)?;
        let resources = raw::Resources::builder(&textured_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .uniform(0, 1, &uniform)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad_at_uv([0.25, 0.25])).build(&context)?;

        window
            .render()
            .draw_raw_2d_with(&textured_pipeline, &resources, [&geometry])
            .draw_raw_2d(&color_only_pipeline, [&geometry])
            .submit()?;

        drop(geometry);
        drop(uniform);
        drop(sampler);
        drop(texture);
        drop(resources);
        drop(textured_pipeline);
        drop(color_only_pipeline);

        let readback = readback_first_2x2(&mut window, target);
        let row_stride = usize::try_from(target_width)
            .expect("target width fits usize")
            .checked_mul(4)
            .expect("row stride fits usize");
        for y in 0..2 {
            let row_start = usize::try_from(y)
                .expect("small row index fits usize")
                .checked_mul(row_stride)
                .expect("row offset fits usize");
            for x in 0..4 {
                let pixel_start = row_start + usize::try_from(x).expect("small x fits usize") * 4;
                let expected = if x < 2 {
                    [128, 0, 0, 255]
                } else {
                    [0, 255, 0, 255]
                };
                assert_eq!(&readback[pixel_start..pixel_start + 4], &expected);
            }
        }

        Ok(())
    }

    fn explicit_swizzled_view(
        context: &Context,
        texture: &Texture2D,
    ) -> VMNLResult<Option<TextureView2D>> {
        let swizzle = TextureComponentMapping::new(
            TextureComponent::Blue,
            TextureComponent::Green,
            TextureComponent::Red,
            TextureComponent::Alpha,
        );
        if context
            .inner
            .device
            .enabled_extensions()
            .khr_portability_subset
            && !context.is_device_feature_enabled(DeviceFeature::ImageViewFormatSwizzle)
        {
            assert_invalid_state_contains(
                TextureView2D::builder(texture)
                    .component_mapping(swizzle)
                    .build(),
                "requires enabled ImageViewFormatSwizzle",
            );
            return Ok(None);
        }

        let view = TextureView2D::builder(texture)
            .component_mapping(swizzle)
            .build()?;
        assert!(view.shares_storage_with(texture));
        assert_eq!(view.requested_component_mapping(), Some(swizzle));
        assert_eq!(view.effective_component_mapping(), swizzle);
        assert_eq!(view.sampled_interpretation(), None);

        let opaque_border_sampler = Sampler::builder(context)
            .config(
                SamplerConfig::nearest()
                    .with_address_u(AddressMode::ClampToBorder)
                    .with_border_color(SamplerBorderColor::FloatOpaqueBlack),
            )
            .build()?;
        assert_invalid_state_contains(
            view.validate_sampler(&opaque_border_sampler),
            "opaque-black border sampling with a non-identity texture view mapping is unsupported",
        );
        assert_invalid_state_contains(
            TextureView2D::builder(texture)
                .format(TextureFormat::Rgba8Srgb)
                .build(),
            "was not enabled when the image was created",
        );

        Ok(Some(view))
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_explicit_texture_views_apply_component_swizzles() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let [target_width, target_height] = window.inner.handle.swapchain.image_extent();
        if target_width < 4 || target_height < 4 {
            log::info!("readback target is smaller than the view test layout; skipped");
            return Ok(());
        }

        let texture = raw_test_texture(&context)?;
        let default_view = texture.view();
        assert_eq!(default_view.effective_format(), TextureFormat::Rgba8Unorm);
        assert_eq!(
            default_view.sampled_interpretation(),
            Some(TextureViewInterpretation::new(
                texture.encoding(),
                texture.alpha_mode(),
            ))
        );

        let Some(swizzled_view) = explicit_swizzled_view(&context, &texture)? else {
            return Ok(());
        };

        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let default_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [0.0, 0.0], [0, 0])?;
        let combined_view_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [2.0, 0.0], [2, 0])?;
        let separate_view_pipeline =
            raw_texture_pipeline_at(&window, SEPARATE_TEXEL_FRAGMENT_SHADER, [0.0, 2.0], [0, 2])?;
        assert_invalid_state_contains(
            raw::Resources::builder(&combined_view_pipeline)
                .sampled_texture_view(0, 0, &swizzled_view, &sampler)
                .sampled_texture_view(0, 0, &swizzled_view, &sampler)
                .build(&context),
            "duplicate binding set 0 binding 0",
        );
        let default_resources = raw::Resources::builder(&default_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;
        let combined_view_resources = raw::Resources::builder(&combined_view_pipeline)
            .sampled_texture_view(0, 0, &swizzled_view, &sampler)
            .build(&context)?;
        let separate_view_resources = raw::Resources::builder(&separate_view_pipeline)
            .texture_view(0, 0, &swizzled_view)
            .sampler(1, 0, &sampler)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;

        window
            .render()
            .draw_raw_2d_with(&default_pipeline, &default_resources, [&geometry])
            .draw_raw_2d_with(
                &combined_view_pipeline,
                &combined_view_resources,
                [&geometry],
            )
            .draw_raw_2d_with(
                &separate_view_pipeline,
                &separate_view_resources,
                [&geometry],
            )
            .submit()?;

        let readback = readback_first_2x2(&mut window, target);
        let row_stride = usize::try_from(target_width)
            .expect("target width fits usize")
            .checked_mul(4)
            .expect("row stride fits usize");
        let bottom_left_pixel = row_stride * 2;
        assert_eq!(&readback[0..4], &[255, 0, 0, 255]);
        assert_eq!(&readback[8..12], &[0, 0, 255, 255]);
        assert_eq!(
            &readback[bottom_left_pixel..bottom_left_pixel + 4],
            &[0, 0, 255, 255]
        );

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn texture_and_explicit_view_resolve_context_defaults_at_build() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let interpretation = TextureViewInterpretation::new(ColorEncoding::Srgb, AlphaMode::Opaque);
        let mapping = TextureComponentMapping::new(
            TextureComponent::Blue,
            TextureComponent::Green,
            TextureComponent::Red,
            TextureComponent::Alpha,
        );
        let defaults = TextureDefaults::default()
            .with_mutable_format_views(Some(true))
            .with_view_format(Some(TextureFormat::Rgba8Srgb))
            .with_view_component_mapping(Some(mapping))
            .with_view_interpretation(Some(interpretation));
        let context = Context::builder().texture_defaults(defaults).build()?;
        assert_eq!(context.texture_defaults(), defaults);

        let pixels = [128, 0, 0, 255];
        let source = PixelSource::new(1, 1, TextureFormat::Rgba8Unorm, &pixels)?;
        let builder = Texture2D::from_pixels(&context, source).with_mutable_format_views(false);
        assert_eq!(builder.mutable_format_views_override(), Some(false));
        let fixed = builder.build()?;
        assert!(!fixed.mutable_format_views_enabled());
        let default_view = fixed.view();
        assert_eq!(default_view.effective_format(), TextureFormat::Rgba8Unorm);
        assert_eq!(
            default_view.effective_component_mapping(),
            TextureComponentMapping::identity()
        );
        assert_invalid_state_contains(
            TextureView2D::builder(&fixed).build(),
            "was not enabled when the image was created",
        );
        let local = TextureView2D::builder(&fixed)
            .format(TextureFormat::Rgba8Unorm)
            .component_mapping(TextureComponentMapping::identity())
            .build()?;
        assert_eq!(local.requested_interpretation(), None);
        assert_eq!(local.sampled_interpretation(), Some(interpretation));

        let builder = Texture2D::from_pixels(
            &context,
            PixelSource::new(1, 1, TextureFormat::Rgba8Unorm, &pixels)?,
        );
        assert_eq!(builder.mutable_format_views_override(), None);
        if !supports_mutable_rgba8_srgb_view(&context) {
            assert!(builder.prepare().is_err());
            return Ok(());
        }
        let inherited = builder.build()?;
        assert!(inherited.mutable_format_views_enabled());
        let view = TextureView2D::builder(&inherited)
            .component_mapping(TextureComponentMapping::identity())
            .use_default_interpretation()
            .build()?;
        assert_eq!(view.requested_format(), None);
        assert_eq!(view.effective_format(), TextureFormat::Rgba8Srgb);
        assert!(view.uses_default_interpretation());
        assert_eq!(view.sampled_interpretation(), None);
        if context
            .inner
            .device
            .enabled_extensions()
            .khr_portability_subset
            && !context.is_device_feature_enabled(DeviceFeature::ImageViewFormatSwizzle)
        {
            assert_invalid_state_contains(
                TextureView2D::builder(&inherited).build(),
                "requires enabled ImageViewFormatSwizzle",
            );
        } else {
            let view = TextureView2D::builder(&inherited).build()?;
            assert_eq!(view.requested_component_mapping(), None);
            assert_eq!(view.effective_component_mapping(), mapping);
            assert_eq!(view.sampled_interpretation(), Some(interpretation));
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn mutable_srgb_view_reinterprets_the_same_rgba8_storage() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        if !supports_mutable_rgba8_srgb_view(&context) {
            log::info!("mutable RGBA8 UNORM/sRGB sampled views are unsupported; skipped");
            return Ok(());
        }

        let mut window = Window::builder().size(640, 480).build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let [target_width, target_height] = window.inner.handle.swapchain.image_extent();
        if target_width < 4 || target_height < 2 {
            log::info!("readback target is smaller than the format-view layout; skipped");
            return Ok(());
        }

        let pixels = [128, 0, 0, 255];
        let builder = Texture2D::from_pixels(
            &context,
            PixelSource::new(1, 1, TextureFormat::Rgba8Unorm, &pixels)?,
        );
        assert!(!builder.mutable_format_views_requested());
        let builder = builder.with_mutable_format_views(true);
        assert!(builder.mutable_format_views_requested());
        let prepared = builder.prepare()?;
        assert!(prepared.mutable_format_views_enabled());
        let texture = prepared.submit()?;
        assert!(texture.mutable_format_views_enabled());
        assert!(texture.supports_view_format(TextureFormat::Rgba8Unorm));
        assert!(texture.supports_view_format(TextureFormat::Rgba8Srgb));

        let interpretation = TextureViewInterpretation::new(ColorEncoding::Srgb, AlphaMode::Opaque);
        let view = TextureView2D::builder(&texture)
            .format(TextureFormat::Rgba8Srgb)
            .interpretation(interpretation)
            .build()?;
        assert!(view.shares_storage_with(&texture));
        assert_eq!(view.requested_format(), Some(TextureFormat::Rgba8Srgb));
        assert_eq!(view.effective_format(), TextureFormat::Rgba8Srgb);
        assert_eq!(view.requested_interpretation(), Some(interpretation));
        assert_eq!(view.sampled_interpretation(), Some(interpretation));

        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let unorm_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [0.0, 0.0], [0, 0])?;
        let srgb_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [2.0, 0.0], [2, 0])?;
        let unorm_resources = raw::Resources::builder(&unorm_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .build(&context)?;
        let srgb_resources = raw::Resources::builder(&srgb_pipeline)
            .sampled_texture_view(0, 0, &view, &sampler)
            .build(&context)?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;

        window
            .render()
            .draw_raw_2d_with(&unorm_pipeline, &unorm_resources, [&geometry])
            .draw_raw_2d_with(&srgb_pipeline, &srgb_resources, [&geometry])
            .submit()?;

        let readback = readback_first_2x2(&mut window, target);
        assert_eq!(&readback[0..4], &[128, 0, 0, 255]);
        let srgb_red = readback[8];
        assert!(
            (54..=56).contains(&srgb_red),
            "unexpected sRGB sample: {srgb_red}"
        );
        assert_eq!(&readback[9..12], &[0, 0, 255]);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_color_blend_presets_match_rgba8_with_and_without_textures() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder()
            .set_clear_color([0, 0, 0, 0])
            .build(&context)?;
        let Some(target) = install_rgba8_blend_target(&mut window)? else {
            return Ok(());
        };

        let pixels = [
            255, 0, 0, 128, 255, 0, 0, 128, // top row
            255, 0, 0, 128, 255, 0, 0, 128, // bottom row
        ];
        let texture = Texture2D::from_pixels(
            &context,
            PixelSource::new(2, 2, TextureFormat::Rgba8Unorm, &pixels)?,
        )
        .build()?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let geometry = raw::Geometry::builder(textured_quad()).build(&context)?;
        let row_stride = usize::try_from(window.inner.handle.swapchain.image_extent()[0])
            .expect("width should fit usize")
            .checked_mul(4)
            .expect("row stride should fit usize");

        for preset in raw_blend_preset_cases() {
            let readback_cases = [
                BlendReadbackCase {
                    name: preset.name,
                    fragment_shader: preset.solid_shader,
                    config: preset.config,
                    effective_config: preset.effective_config,
                    texture_binding: None,
                    expected: preset.expected,
                },
                BlendReadbackCase {
                    name: preset.name,
                    fragment_shader: preset.texture_shader,
                    config: preset.config,
                    effective_config: preset.effective_config,
                    texture_binding: Some((&texture, &sampler)),
                    expected: preset.expected,
                },
            ];
            for case in readback_cases {
                assert_raw_blend_output(
                    &mut window,
                    &context,
                    &target,
                    row_stride,
                    &geometry,
                    case,
                )?;
            }
        }

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_separate_sampled_resources_pair_distinct_samplers() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        assert_raw_pipeline_layout_rejections(&window);
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };

        let texture = raw_test_texture(&context)?;
        let nearest_sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let linear_sampler = Sampler::builder(&context)
            .config(SamplerConfig::linear())
            .build()?;

        let separate_pipeline = raw_texture_pipeline(&window, SEPARATE_TEXTURE_FRAGMENT_SHADER)?;
        assert_invalid_state_contains(
            raw::Resources::builder(&separate_pipeline)
                .texture(0, 0, &texture)
                .sampler(1, 0, &nearest_sampler)
                .build(&context),
            "missing set 2 binding 0",
        );
        assert_invalid_state_contains(
            raw::Resources::builder(&separate_pipeline)
                .texture(0, 0, &texture)
                .sampler(1, 0, &nearest_sampler)
                .sampler(1, 0, &linear_sampler)
                .sampler(2, 0, &linear_sampler)
                .build(&context),
            "duplicate binding set 1 binding 0",
        );
        assert_invalid_state_contains(
            raw::Resources::builder(&separate_pipeline)
                .sampler(0, 0, &nearest_sampler)
                .sampler(1, 0, &nearest_sampler)
                .sampler(2, 0, &linear_sampler)
                .build(&context),
            "set 0 binding 0 resource does not match",
        );
        let separate_resources = raw::Resources::builder(&separate_pipeline)
            .texture(0, 0, &texture)
            .sampler(1, 0, &nearest_sampler)
            .sampler(2, 0, &linear_sampler)
            .build(&context)?;
        let separate_geometry =
            raw::Geometry::builder(textured_quad_at_uv([0.375, 0.25])).build(&context)?;

        window
            .render()
            .draw_raw_2d_with(
                &separate_pipeline,
                &separate_resources,
                [&separate_geometry],
            )
            .submit()?;
        let readback = readback_first_2x2(&mut window, target);
        assert_eq!(&readback[0..4], &[255, 64, 0, 255]);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_combined_and_separate_bindings_distinguish_linear_filtering() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().size(640, 480).build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let [target_width, target_height] = window.inner.handle.swapchain.image_extent();
        if target_width < 8 || target_height < 2 {
            log::info!("readback target is smaller than the filter test layout; skipped");
            return Ok(());
        }

        let texture = raw_test_texture(&context)?;
        let nearest_sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let linear_sampler = Sampler::builder(&context)
            .config(SamplerConfig::linear())
            .build()?;
        if let Err(error) = texture.view().validate_sampler(&linear_sampler) {
            log::info!("linear filtering is unsupported for the test image: {error}; skipped");
            return Ok(());
        }

        let combined_nearest_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [0.0, 0.0], [0, 0])?;
        let combined_linear_pipeline =
            raw_texture_pipeline_at(&window, TEXTURED_FRAGMENT_SHADER, [2.0, 0.0], [2, 0])?;
        let separate_nearest_pipeline = raw_texture_pipeline_at(
            &window,
            SEPARATE_NORMALIZED_FRAGMENT_SHADER,
            [4.0, 0.0],
            [4, 0],
        )?;
        let separate_linear_pipeline = raw_texture_pipeline_at(
            &window,
            SEPARATE_NORMALIZED_FRAGMENT_SHADER,
            [6.0, 0.0],
            [6, 0],
        )?;
        let combined_nearest_resources = raw::Resources::builder(&combined_nearest_pipeline)
            .sampled_texture(0, 0, &texture, &nearest_sampler)
            .build(&context)?;
        let combined_linear_resources = raw::Resources::builder(&combined_linear_pipeline)
            .sampled_texture(0, 0, &texture, &linear_sampler)
            .build(&context)?;
        let separate_nearest_resources = raw::Resources::builder(&separate_nearest_pipeline)
            .texture(0, 0, &texture)
            .sampler(1, 0, &nearest_sampler)
            .build(&context)?;
        let separate_linear_resources = raw::Resources::builder(&separate_linear_pipeline)
            .texture(0, 0, &texture)
            .sampler(1, 0, &linear_sampler)
            .build(&context)?;
        let geometry =
            raw::Geometry::builder(textured_quad_at_uv([0.375, 0.375])).build(&context)?;

        window
            .render()
            .draw_raw_2d_with(
                &combined_nearest_pipeline,
                &combined_nearest_resources,
                [&geometry],
            )
            .draw_raw_2d_with(
                &combined_linear_pipeline,
                &combined_linear_resources,
                [&geometry],
            )
            .draw_raw_2d_with(
                &separate_nearest_pipeline,
                &separate_nearest_resources,
                [&geometry],
            )
            .draw_raw_2d_with(
                &separate_linear_pipeline,
                &separate_linear_resources,
                [&geometry],
            )
            .submit()?;

        let readback = readback_first_2x2(&mut window, target);
        for x_offset in [0, 16] {
            assert_eq!(&readback[x_offset..x_offset + 4], &[255, 0, 0, 255]);
        }
        // At (0.375, 0.375), bilinear weights produce (0.625, 0.25, 0.25, 1.0).
        // Allow one UNORM step for implementation rounding while checking both layouts.
        for x_offset in [8, 24] {
            let observed = &readback[x_offset..x_offset + 4];
            let expected = [159_u8, 64, 64, 255];
            for (channel, (actual, expected)) in observed.iter().zip(expected).enumerate() {
                assert!(
                    actual.abs_diff(expected) <= 1,
                    "linear sample channel {channel}: expected {expected} ±1, got {actual}"
                );
            }
        }

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_depth_gather_rejects_both_sampler_coordinate_modes() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let window = Window::builder().build(&context)?;
        let texture = raw_test_texture(&context)?;
        let combined = raw_texture_pipeline(&window, COMBINED_DEPTH_GATHER_SHADER)?;
        let separate = raw_texture_pipeline(&window, SEPARATE_DEPTH_GATHER_SHADER)?;
        for config in [
            SamplerConfig::nearest(),
            SamplerConfig::nearest()
                .with_coordinate_mode(SamplerCoordinateMode::Texel)
                .with_max_lod(SamplerLodLimit::Value(0.0)),
        ] {
            let sampler = Sampler::builder(&context).config(config).build()?;
            assert_invalid_state_contains(
                raw::Resources::builder(&combined)
                    .sampled_texture(0, 0, &texture, &sampler)
                    .build(&context),
                "set 0 binding 0 requires depth comparison",
            );
            assert_invalid_state_contains(
                raw::Resources::builder(&separate)
                    .texture(0, 0, &texture)
                    .sampler(1, 0, &sampler)
                    .build(&context),
                "set 1 binding 0 requires depth comparison",
            );
        }

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_texel_sampler_requires_explicit_static_zero_lod() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut window = Window::builder().build(&context)?;
        let Some(target) = install_rgba8_readback_target(&mut window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let texture = raw_test_texture(&context)?;
        let texel_pipeline = raw_texture_pipeline(&window, SEPARATE_TEXEL_FRAGMENT_SHADER)?;
        let texel_sampler = Sampler::builder(&context)
            .config(
                SamplerConfig::nearest()
                    .with_coordinate_mode(SamplerCoordinateMode::Texel)
                    .with_max_lod(SamplerLodLimit::Value(0.0)),
            )
            .build()?;
        let texel_resources = raw::Resources::builder(&texel_pipeline)
            .texture(0, 0, &texture)
            .sampler(1, 0, &texel_sampler)
            .build(&context)?;
        let texel_geometry =
            raw::Geometry::builder(textured_quad_at_uv([0.5, 0.5])).build(&context)?;

        let implicit_pipeline = raw_texture_pipeline(&window, SEPARATE_IMPLICIT_FRAGMENT_SHADER)?;
        assert_invalid_state_contains(
            raw::Resources::builder(&implicit_pipeline)
                .texture(0, 0, &texture)
                .sampler(1, 0, &texel_sampler)
                .build(&context),
            "incompatible with texel coordinates",
        );

        let nonzero_lod_pipeline =
            raw_texture_pipeline(&window, SEPARATE_NONZERO_LOD_FRAGMENT_SHADER)?;
        assert_invalid_state_contains(
            raw::Resources::builder(&nonzero_lod_pipeline)
                .texture(0, 0, &texture)
                .sampler(1, 0, &texel_sampler)
                .build(&context),
            "explicit LOD zero",
        );

        window
            .render()
            .draw_raw_2d_with(&texel_pipeline, &texel_resources, [&texel_geometry])
            .submit()?;
        let readback = readback_first_2x2(&mut window, target);
        assert_eq!(&readback[0..4], &[255, 0, 0, 255]);

        Ok(())
    }

    #[test]
    #[ignore = "Requires Vulkan + GLFW display."]
    fn raw_frame_uniform_texture_upload_is_shared_by_two_windows() -> VMNLResult<()> {
        let _guard = crate::test_support::gpu_test_guard();
        let context = Context::new()?;
        let mut first_window = Window::builder().build(&context)?;
        let mut second_window = Window::builder().build(&context)?;
        let Some(first_target) = install_rgba8_readback_target(&mut first_window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };
        let Some(second_target) = install_rgba8_readback_target(&mut second_window) else {
            log::info!("R8G8B8A8_UNORM color+transfer target is unsupported; skipped");
            return Ok(());
        };

        let first_pipeline =
            raw_texture_pipeline(&first_window, TEXTURED_FRAME_UNIFORM_FRAGMENT_SHADER)?;
        let second_pipeline =
            raw_texture_pipeline(&second_window, TEXTURED_FRAME_UNIFORM_FRAGMENT_SHADER)?;
        let mut first_uniform =
            raw::FrameUniform::builder(TextureTint { tint: [1.0; 4] }).build(&first_window)?;
        let mut second_uniform =
            raw::FrameUniform::builder(TextureTint { tint: [1.0; 4] }).build(&second_window)?;

        // Keep the transfer observable as pending while both consumers are prepared.
        let texel_count = usize::try_from(PENDING_UPLOAD_EXTENT)
            .expect("upload extent should fit usize")
            .checked_mul(
                usize::try_from(PENDING_UPLOAD_EXTENT).expect("upload extent should fit usize"),
            )
            .expect("upload texel count should fit usize");
        let pixels = [255_u8, 0, 0, 255].repeat(texel_count);
        let texture = Texture2D::from_pixels(
            &context,
            PixelSource::new(
                PENDING_UPLOAD_EXTENT,
                PENDING_UPLOAD_EXTENT,
                TextureFormat::Rgba8Unorm,
                &pixels,
            )?,
        )
        .prepare()?
        .submit()?;
        let sampler = Sampler::builder(&context)
            .config(SamplerConfig::nearest())
            .build()?;
        let first_resources = raw::Resources::builder(&first_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .frame_uniform(0, 1, &first_uniform)
            .build(&context)?;
        let second_resources = raw::Resources::builder(&second_pipeline)
            .sampled_texture(0, 0, &texture, &sampler)
            .frame_uniform(0, 1, &second_uniform)
            .build(&context)?;
        assert_eq!(
            texture.initial_upload().wait(Some(Duration::ZERO))?,
            UploadWaitOutcome::TimedOut,
            "the two-window scenario requires an upload confirmed pending before submission",
        );

        let geometry = raw::Geometry::builder(textured_quad_at_uv([0.5, 0.5])).build(&context)?;
        first_window
            .render()
            .write_frame_uniform(
                &mut first_uniform,
                TextureTint {
                    tint: [0.5, 1.0, 1.0, 1.0],
                },
            )
            .draw_raw_2d_with(&first_pipeline, &first_resources, [&geometry])
            .submit()?;
        second_window
            .render()
            .write_frame_uniform(
                &mut second_uniform,
                TextureTint {
                    tint: [0.25, 1.0, 1.0, 1.0],
                },
            )
            .draw_raw_2d_with(&second_pipeline, &second_resources, [&geometry])
            .submit()?;

        // Both frames are submitted before either readback waits for completion.
        let first_readback = readback_first_2x2(&mut first_window, first_target);
        let second_readback = readback_first_2x2(&mut second_window, second_target);
        let first_row_stride =
            usize::try_from(first_window.inner.handle.swapchain.image_extent()[0])
                .expect("target width should fit usize")
                .checked_mul(4)
                .expect("row stride should fit usize");
        let second_row_stride =
            usize::try_from(second_window.inner.handle.swapchain.image_extent()[0])
                .expect("target width should fit usize")
                .checked_mul(4)
                .expect("row stride should fit usize");
        assert_first_2x2_color(&first_readback, first_row_stride, [128, 0, 0, 255]);
        assert_first_2x2_color(&second_readback, second_row_stride, [64, 0, 0, 255]);

        Ok(())
    }
}
