# Indexed textured shapes

## Public path

Import `TexturedVertex2D`, `TexturedShapeBuilder` and `TexturedShape` from
`vmnl_graphics::d2`. `Shape::indexed_textured(vertices, indices, view)` starts the
builder. `build(&Window)` creates a shape for that window. Submit it through
`FrameRenderer::draw2d` alongside other 2D or raw passes.

Like `Shape`, a built `TexturedShape` carries a stored [`Transform2D`](transform2d.md)
(`transform()` / `set_transform()`, identity by default) that the managed textured
pipeline applies per draw through its push block, and `FrameRenderer::draw2d_items`
per-draw overrides apply to it exactly as for color shapes.

## Geometry and defaults

Positions are framebuffer pixels starting at the top left. UVs are finite normalized
coordinates over the entire view. Coordinates outside the unit square follow the
sampler's address modes. The builder accepts repeated indices and degenerate
triangles. It validates triangle counts and indices before positions and UVs.

The default tint is opaque white. The default sampler uses `SamplerConfig::default()`.
Set `sampler` to reuse a normalized sampler from the same context.
`buffer_memory_preference` sets the preferred placement of both geometry buffers.

| Type | Methods and fields |
|---|---|
| `TexturedVertex2D` | `position`, `color`, `uv` |
| `TexturedShapeBuilder` | `buffer_memory_preference`, `sampler`, `tint`, `modulation_encoding`, `color_blend`, `build` |
| `TexturedShape` | `view`, `sampler_config`, `tint`, `modulation_encoding`, `color_blend_config` |

## Color and alpha

1. Declare the RGB encoding and alpha mode of the source bytes through
   [`PixelSource`](../texture/descriptors.md#pixelsource), or use the supported
   [PNG decoder](../texture/png_decode.md). PNG defaults to sRGB for untagged input and
   straight alpha when the image supplies alpha. Upload preserves the prepared channel values.
2. Sample the view. Its declaration must match the format. Native `Rgba8Srgb` decodes
   RGB to linear light. `Rgba8Unorm` normalizes the stored channel values, which this
   managed path treats as linear color. The view shares the texture's image storage.
   For premultiplied sRGB data, encode the RGB channels after multiplying in linear light.
3. Modulate the sampled values and blend using the resolved alpha policy below.
4. Write to the resolved sRGB attachment. Vulkan encodes the blended RGB once and stores
   linear alpha. The presentation engine interprets the stored pixels using the selected
   color space.

Vertex and tint RGB are linear coefficients by default. An explicit
`modulation_encoding(ColorEncoding::Srgb)` decodes both to linear RGB on the CPU before
interpolation. Their alpha values are always linear. If `M` is the combined modulation
of interpolated vertex color and tint, the shader emits:

| View alpha | Output RGB | Output alpha | Default blend |
|---|---|---|---|
| `Straight` | sampled RGB × `M.rgb` | sampled alpha × `M.a` | Straight source-over |
| `Premultiplied` | sampled RGB × `M.rgb` × `M.a` | sampled alpha × `M.a` | Premultiplied source-over |
| `Opaque` | sampled RGB × `M.rgb` | `M.a` | Straight source-over |

A `color_blend` override changes the blend state while keeping the selected shader
output representation. A transparent sampler border requires an alpha-bearing
interpretation like `Straight` or `Premultiplied`.

For destination RGB `D` and shader output `S`, the default straight blend computes
`S.rgb × S.a + D.rgb × (1 − S.a)`. The premultiplied blend computes
`S.rgb + D.rgb × (1 − S.a)`. Both compute alpha as `S.a + D.a × (1 − S.a)`.

The first managed output route requires a native BGRA8 or RGBA8 sRGB attachment with
`SRGB_NON_LINEAR` presentation. Blending operates in linear light and the attachment
applies the output transfer to RGB. Existing color-only and raw shaders continue
to use their own input and output contracts. See the
[surface target matrix](../window/surface_color.md#platform-vulkan-and-display-constraints)
and [Vulkan framebuffer blending](https://docs.vulkan.org/spec/latest/chapters/framebuffer.html#framebuffer-blending).

## Errors, costs, and ownership

An unsupported target pair returns `UnsupportedManagedColorTarget { pair }` from
`build` before managed geometry or pipeline allocation. The window retains its selected pair and
can still submit raw draws. Invalid geometry, unknown or conflicting view interpretation,
incompatible samplers, and a foreign window at submission return `InvalidState`.
An incompatible source format and encoding also returns `InvalidState`, during
pixel preparation. Unsupported PNG profiles and source features return
`UnsupportedTextureSource`. Malformed PNG data returns `TextureDecodeFailed`.

Building initializes two geometry buffers, compiles the managed shaders, and creates
one pipeline and descriptor set per shape. An omitted sampler creates one sampler.
The shape retains the view and its binding. Submission joins pending uploads and
reuses those resources across frames and ordinary resize. Build and draw on the
window thread.

Follow [Verify textured color and alpha](../../workflows/verify_texture_color.md) to run the
visual scenario and reproduce the structured errors.
