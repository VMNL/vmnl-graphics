// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Vulkan graphics pipeline and shader module creation helpers.

use super::VMNLWindow;
use crate::common::{BlendMode, ColorBlendConfig, ShaderSource};
use crate::d2::{GpuTexturedVertex2D, GpuVertex2D};
use crate::window::shaders::{
    VertexShaderInterface, WindowShaders, DEFAULT_FRAGMENT_SHADER, DEFAULT_TRANSFORM_VERTEX_SHADER,
    DEFAULT_VERTEX_SHADER, TEXTURED_TRANSFORM_FRAGMENT_SHADER, TEXTURED_TRANSFORM_VERTEX_SHADER,
};
use crate::{VMNLError, VMNLErrorKind, VMNLResult, Window};

/// Size in bytes of the managed color push block (std430: `vec4 viewport` + two `vec4` rows).
pub(crate) const TRANSFORM_PUSH_CONSTANT_SIZE: u32 = 48;

/// Size in bytes of the managed textured push block (std430: the color block + `uint alpha_mode`,
/// as reflected by SPIR-V).
pub(crate) const TEXTURED_TRANSFORM_PUSH_CONSTANT_SIZE: u32 = 52;
use std::sync::Arc;
use vulkano::{
    device::Device,
    pipeline::{
        graphics::color_blend::{AttachmentBlend, ColorBlendAttachmentState, ColorBlendState},
        graphics::depth_stencil::DepthStencilState,
        graphics::input_assembly::InputAssemblyState,
        graphics::multisample::MultisampleState,
        graphics::rasterization::RasterizationState,
        graphics::vertex_input::{Vertex as VulkanoVertex, VertexDefinition, VertexInputState},
        graphics::viewport::ViewportState,
        graphics::GraphicsPipelineCreateInfo,
        layout::PipelineDescriptorSetLayoutCreateInfo,
        DynamicState, GraphicsPipeline, PipelineLayout, PipelineShaderStageCreateInfo,
    },
    render_pass::{RenderPass, Subpass},
    shader::{EntryPoint, ShaderModule},
};

impl VMNLWindow {
    /// Builds both 2D blend variants against the same attachment-compatible render pass.
    pub(super) fn create_2d_pipelines(
        device: &Arc<Device>,
        render_pass: &Arc<RenderPass>,
        shaders: &WindowShaders,
    ) -> VMNLResult<(Arc<GraphicsPipeline>, Arc<GraphicsPipeline>)> {
        // Layout preflight: the managed interface pushes a 48-byte block per draw.
        if shaders.vertex_interface == VertexShaderInterface::Managed {
            let max_push_constants_size = device
                .physical_device()
                .properties()
                .max_push_constants_size;
            if max_push_constants_size < TRANSFORM_PUSH_CONSTANT_SIZE {
                return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
                    "managed transform interface requires a max push constant size of \
                     {TRANSFORM_PUSH_CONSTANT_SIZE} bytes, device provides {max_push_constants_size}"
                ))));
            }
        }
        Ok((
            Self::create_graphics_pipeline(device, render_pass, shaders, BlendMode::Opaque)?,
            Self::create_graphics_pipeline(device, render_pass, shaders, BlendMode::Alpha)?,
        ))
    }

    /// Load a shader from GLSL source code, compile it, and create a Vulkan shader module.
    ///
    /// Returns an `Arc<ShaderModule>` representing the compiled shader module, or an error if compilation or creation fails.
    ///
    /// # Arguments
    /// - `device`: Vulkan logical device used to create the shader module.
    /// - `compiler`: Shader compiler instance for compiling GLSL source code.
    /// - `source`: GLSL source code of the shader.
    /// - `kind`: The kind of shader (vertex, fragment, etc.) to compile.
    /// - `input_file_name`: Name used by the shader compiler for diagnostics.
    fn load_shader_from_src(
        device: &Arc<Device>,
        compiler: &shaderc::Compiler,
        source: &str,
        kind: shaderc::ShaderKind,
        input_file_name: &str,
    ) -> VMNLResult<Arc<ShaderModule>> {
        log::debug!("compiling {kind:?} shader from {input_file_name}");
        let artifact = compiler
            .compile_into_spirv(source, kind, input_file_name, "main", None)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanShaderCompilationFailed))?;

        // SAFETY: shaderc successfully compiled `artifact` into valid SPIR-V.
        unsafe {
            ShaderModule::new(
                device.clone(),
                vulkano::shader::ShaderModuleCreateInfo::new(artifact.as_binary()),
            )
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanShaderModuleCreationFailed))
        }
    }

    /// Load a shader from a file path, compile it, and create a Vulkan shader module.
    ///
    /// Returns an `Arc<ShaderModule>` representing the compiled shader module, or an error if compilation or creation fails.
    ///
    /// # Arguments
    /// - `device`: Vulkan logical device used to create the shader module.
    /// - `compiler`: Shader compiler instance for compiling GLSL source code.
    /// - `path`: File path to the shader source code.
    /// - `kind`: The kind of shader (vertex, fragment, etc.) to compile.
    fn load_shader_from_path(
        device: &Arc<Device>,
        compiler: &shaderc::Compiler,
        path: &std::path::Path,
        kind: shaderc::ShaderKind,
    ) -> VMNLResult<Arc<ShaderModule>> {
        log::debug!("loading {kind:?} shader from {}", path.display());
        let source = std::fs::read_to_string(path)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanShaderCompilationFailed))?;

        let input_file_name = path.display().to_string();
        Self::load_shader_from_src(device, compiler, &source, kind, &input_file_name)
    }

    /// Loads the built-in default vertex shader for the selected shader interface.
    fn load_default_vertex_shader(
        device: &Arc<Device>,
        compiler: &shaderc::Compiler,
        interface: VertexShaderInterface,
    ) -> VMNLResult<Arc<ShaderModule>> {
        let source = match interface {
            VertexShaderInterface::Managed => DEFAULT_TRANSFORM_VERTEX_SHADER,
            VertexShaderInterface::Legacy => DEFAULT_VERTEX_SHADER,
        };
        Self::load_shader_from_src(
            device,
            compiler,
            source,
            shaderc::ShaderKind::Vertex,
            "default.vert",
        )
    }

    /// Creates and configure a Vulkan graphics pipeline.
    ///
    /// Returns an `Arc<GraphicsPipeline>` representing the created graphics pipeline.
    ///
    /// # Arguments
    /// - `device`: Logical Vulkan device.
    /// - `render_pass`: Render pass the pipeline must be compatible with.
    /// - `shaders`: Optional client shaders for the color-only path.
    /// - `blend_mode`: Opaque or alpha blending for color-only draws.
    ///
    /// # Sources
    /// <https://registry.khronos.org/vulkan/specs/1.3-extensions/html/chap9.html>
    /// <https://docs.rs/vulkano/latest/vulkano/pipeline/graphics>/
    pub(super) fn create_graphics_pipeline(
        device: &Arc<Device>,
        render_pass: &Arc<RenderPass>,
        shaders: &WindowShaders,
        blend_mode: BlendMode,
    ) -> VMNLResult<Arc<GraphicsPipeline>> {
        let attachment = match blend_mode {
            BlendMode::Opaque => ColorBlendAttachmentState::default(),
            BlendMode::Alpha => ColorBlendAttachmentState {
                blend: Some(AttachmentBlend::alpha()),
                ..Default::default()
            },
        };
        let expected_pc_size = match shaders.vertex_interface {
            VertexShaderInterface::Managed => TRANSFORM_PUSH_CONSTANT_SIZE,
            VertexShaderInterface::Legacy => 8,
        };
        Self::create_2d_pipeline::<GpuVertex2D>(
            device,
            render_pass,
            shaders,
            ColorBlendState::with_attachment_states(1, attachment),
            expected_pc_size,
        )
    }

    fn create_2d_pipeline<T: VulkanoVertex>(
        device: &Arc<Device>,
        render_pass: &Arc<RenderPass>,
        shaders: &WindowShaders,
        blend: ColorBlendState,
        expected_pc_size: u32,
    ) -> VMNLResult<Arc<GraphicsPipeline>> {
        let compiler: shaderc::Compiler = shaderc::Compiler::new()
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanShaderCompilationFailed))?;
        let vs: Arc<ShaderModule> = match shaders.vertex.as_ref() {
            Some(ShaderSource::Src(source)) => Self::load_shader_from_src(
                device,
                &compiler,
                source,
                shaderc::ShaderKind::Vertex,
                "user.vert",
            )?,
            Some(ShaderSource::Path(path)) => Self::load_shader_from_path(
                device,
                &compiler,
                path.as_path(),
                shaderc::ShaderKind::Vertex,
            )?,
            _ => Self::load_default_vertex_shader(device, &compiler, shaders.vertex_interface)?,
        };
        let fs: Arc<ShaderModule> = match shaders.fragment.as_ref() {
            Some(ShaderSource::Src(source)) => Self::load_shader_from_src(
                device,
                &compiler,
                source,
                shaderc::ShaderKind::Fragment,
                "user.frag",
            )?,
            Some(ShaderSource::Path(path)) => Self::load_shader_from_path(
                device,
                &compiler,
                path.as_path(),
                shaderc::ShaderKind::Fragment,
            )?,
            _ => Self::load_shader_from_src(
                device,
                &compiler,
                DEFAULT_FRAGMENT_SHADER,
                shaderc::ShaderKind::Fragment,
                "default.frag",
            )?,
        };
        let vs: EntryPoint = vs
            .entry_point("main")
            .ok_or_else(|| VMNLError::new(VMNLErrorKind::VulkanShaderCompilationFailed))?;
        // Preflight the declared push-constant block against the selected interface, so a
        // custom vertex shader with the wrong block size fails at window creation instead of
        // at command recording. The managed interface requires exactly the 48-byte block
        // (viewport @0, row_x @16, row_y @32); the legacy interface requires `vec2
        // window_size` (8 bytes).
        let requirements = vs.info().push_constant_requirements;
        let valid = matches!(requirements, Some(range)
            if range.offset == 0 && range.size == expected_pc_size);
        if !valid {
            return Err(VMNLError::new(VMNLErrorKind::InvalidState(format!(
                "custom 2D vertex shader must declare a {expected_pc_size}-byte push-constant \
                 block at offset 0, found {:?}",
                requirements.map(|r| (r.offset, r.size))
            ))));
        }
        let fs: EntryPoint = fs
            .entry_point("main")
            .ok_or_else(|| VMNLError::new(VMNLErrorKind::VulkanShaderCompilationFailed))?;
        let stages: [PipelineShaderStageCreateInfo; 2] = [
            PipelineShaderStageCreateInfo::new(vs.clone()),
            PipelineShaderStageCreateInfo::new(fs),
        ];
        let layout: Arc<PipelineLayout> = PipelineLayout::new(
            device.clone(),
            PipelineDescriptorSetLayoutCreateInfo::from_stages(&stages)
                .into_pipeline_layout_create_info(device.clone())
                .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanPipelineLayoutCreationFailed))?,
        )
        .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanPipelineLayoutCreationFailed))?;
        let subpass: Subpass = Subpass::from(render_pass.clone(), 0)
            .ok_or_else(|| VMNLError::new(VMNLErrorKind::VulkanRenderPassCreationFailed))?;
        let vertex_input_state: VertexInputState = T::per_vertex()
            .definition(&vs)
            .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanValidationFailed))?;
        GraphicsPipeline::new(
            device.clone(),
            None,
            GraphicsPipelineCreateInfo {
                stages: stages.into_iter().collect(),
                vertex_input_state: Some(vertex_input_state),
                input_assembly_state: Some(InputAssemblyState::default()),
                viewport_state: Some(ViewportState::default()),
                dynamic_state: [DynamicState::Viewport].into_iter().collect(),
                rasterization_state: Some(RasterizationState::default()),
                multisample_state: Some(MultisampleState::default()),
                depth_stencil_state: subpass
                    .subpass_desc()
                    .depth_stencil_attachment
                    .as_ref()
                    .map(|_| DepthStencilState::default()),
                color_blend_state: Some(blend),
                subpass: Some(subpass.into()),
                ..GraphicsPipelineCreateInfo::layout(layout)
            },
        )
        .map_err(|_| VMNLError::new(VMNLErrorKind::VulkanPipelineCreationFailed))
    }
}

impl Window {
    pub(crate) fn create_textured_2d_pipeline(
        &self,
        blend: ColorBlendConfig,
    ) -> VMNLResult<Arc<GraphicsPipeline>> {
        VMNLWindow::create_2d_pipeline::<GpuTexturedVertex2D>(
            &self.device(),
            &self.render_pass(),
            &WindowShaders {
                vertex: Some(ShaderSource::Src(TEXTURED_TRANSFORM_VERTEX_SHADER.into())),
                fragment: Some(ShaderSource::Src(TEXTURED_TRANSFORM_FRAGMENT_SHADER.into())),
                vertex_interface: VertexShaderInterface::Managed,
            },
            crate::raw::color_blend_state(blend),
            TEXTURED_TRANSFORM_PUSH_CONSTANT_SIZE,
        )
    }
}
