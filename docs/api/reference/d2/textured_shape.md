# Indexed textured shapes

## Public path

Import `TexturedVertex2D`, `TexturedShapeBuilder` and `TexturedShape` from
`vmnl_graphics::d2`. Start with `Shape::indexed_textured(vertices, indices, view)`
for an explicit view, or `Shape::indexed_textured_from_texture(vertices, indices, texture)`
to sample the texture's default view. Both return the same builder. `build(&Window)`
creates a shape for that window. Submit it through
`FrameRenderer::draw2d` alongside other 2D or raw passes.

Built-in shapes return the same builder from `textured(&TextureView2D)` and
`textured_from_texture(&Texture2D)`. These selectors reuse the normal geometry
configuration of each shape and give each vertex a UV from the mesh's bounds.

| Shape constructors | Bounds used for planar UVs |
|---|---|
| [`Shape::rect`](shapes/rect_builder.md#public-api) | Sharp or rounded mesh before placement and rotation |
| [`Shape::circle`](shapes/circle_builder.md#public-api) | Circle, ellipse, or sector mesh before applying the configured center, including any outline and caps |
| [`Shape::triangle`](shapes/triangle_builder.md#public-api), [`Shape::polygon`](shapes/polygon_builder.md#public-api) | Bounds of the triangle or polygon vertices |
| [`Shape::line`](shapes/line_builder.md#public-api), [`Shape::polyline`](shapes/polyline_builder.md#public-api) | Bounds of the tessellated stroke, including caps and joins |

Configure the shape before selecting its texture. The selection tessellates and
maps UVs on the CPU. The same fill and outline settings govern coverage, and vertex
colors modulate the texture. Use the returned builder to configure the sampler, region,
UV transform and material. Build for a window with the managed sRGB target.

## Geometry and defaults

Positions are framebuffer pixels starting at the top left. The builder accepts
repeated indices and degenerate triangles. It validates triangle counts and indices
before positions and UVs.

UVs are finite coordinates local to the selected region. Set
`texture_region(PixelRect)` to choose a rectangle in base-mip texels relative to the
view's top-left corner. Set `uv_transform(UvTransform)` to apply scale and offset
before mapping into the view. For example, on a 64×32 view, the region `(16, 0, 16, 32)`
maps local U values from 0 through 1 into normalized U values from 0.25 through 0.5
with the identity transform. The whole view and the identity transform are the
defaults, so existing normalized UVs keep their meaning. UVs outside the region can
sample the rest of the view. The sampler's address modes apply at the view boundaries.
See [UV mapping](uv_mapping.md) for the formula.

`requested_texture_region()` preserves the optional rectangle supplied to the
builder. `texture_region()` reports the resolved rectangle even when the whole view
was selected. `uv_transform()` returns the applied transform.

The default tint is opaque white. The default sampler uses `SamplerConfig::default()`.
Set `sampler` to reuse a sampler from the same context. The default normalized route
divides view texel coordinates by the view extent and lets the shader select LOD
implicitly. The texel route passes view texel coordinates to the shader and samples
at explicit LOD zero. On the 64×32 view above, the same region maps local U from 0
through 1 to texel coordinates 16 through 32. Both modes take the same region-local
input UVs. Inspect `sampler_config().coordinate_mode()` to see which mode was built.

For texel sampling, use `SamplerConfig::nearest()` with
`with_coordinate_mode(SamplerCoordinateMode::Texel)` and
`with_max_lod(SamplerLodLimit::Value(0.0))`. This route uses a 2D view of a single
layer and mip level. The sampler requires matching min and mag filters, nearest mip
filtering, zero LOD limits and bias, disabled anisotropy, and clamp-to-edge or
clamp-to-border addressing.

`buffer_memory_preference` sets the preferred placement of both geometry buffers.

| Type | Methods and fields |
|---|---|
| `TexturedVertex2D` | `position`, `color`, `uv` |
| `TexturedShapeBuilder` | `texture_region`, `uv_transform`, `buffer_memory_preference`, `sampler`, `tint`, `modulation_encoding`, `color_blend`, `build` |
| `TexturedShape` | `view`, `requested_texture_region`, `texture_region`, `uv_transform`, `sampler_config`, `tint`, `modulation_encoding`, `color_blend_config` |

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
For color-only draws, use [`Shape::set_color_blend`](shapes/shape.md#public-api) with
the same `ColorBlendConfig` type.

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
can still submit raw draws. Invalid geometry, a region outside the view, an invalid
mapped UV, unknown or conflicting view interpretation, incompatible samplers and
a foreign window at submission return `InvalidState`.
An incompatible source format and encoding also returns `InvalidState`, during
pixel preparation. Unsupported PNG profiles and source features return
`UnsupportedTextureSource`. Malformed PNG data returns `TextureDecodeFailed`.

Building maps the vertex UVs on the CPU, initializes two geometry buffers, compiles
the managed shaders, and creates one pipeline and descriptor set per shape. An omitted
sampler creates one sampler.
The shape retains the view and its binding. Submission joins pending uploads and
reuses those resources across frames and ordinary resize. Build and draw on the
window thread.

Follow [Verify textured color and alpha](../../workflows/verify_texture_color.md) to run the
visual scenario and reproduce the structured errors.
