# Verify textured color and alpha

Run the managed example on a Vulkan device and display with a reported
`B8G8R8A8_SRGB / SRGB_NON_LINEAR` or `R8G8B8A8_SRGB / SRGB_NON_LINEAR` pair.

```bash
just run d2_textured_color
VMNL_TEXTURE_COLOR=linear just run d2_textured_color
```

The example builds two 2 × 2 textures for the same scene. The four cells contain
red, green, blue, and white with alpha byte 128. The left texture uses straight
alpha. The right texture stores RGB premultiplied in linear light. Its bright
channels are byte 188 in the sRGB run and byte 128 in the linear run. Both
paths pass linear tint coefficients `[224, 160, 255, 192] / 255` to the
managed shader. The logs show the declared source encoding, modulation
encoding, resolved blend factors, and window target.

Native sampling delivers linear RGB for the sRGB texture and normalized linear
values for the linear UNORM texture. Vertex and tint alpha stay linear. In the
premultiplied path, tint opacity also scales premultiplied RGB. The two
source-over blend configurations composite in linear light and the sRGB
attachment applies the output transfer once. See the
[managed shape contract](../reference/d2/textured_shape.md#color-and-alpha).

## Verify the image

1. Keep the reported format and space for both runs. The four cells should align
   and the two panels should match over black and over white, within input
   quantization. The white backdrop should cross both panels at the same height.
2. Enlarge the window while keeping both panels visible. Check the match again
   and verify that the texture stays in place in framebuffer pixels. Escape closes
   the example.
3. On the same device, display, and resolved format/color-space pair, run
   `just run d2_rectangle` and check for a solid cyan rectangle on a dark
   background. Run `just run window_custom_shaders` and check for a warm-shaded
   gradient triangle and a translucent orange rectangle. Both examples print
   their resolved pair. `VMNL_INLINE_SHADERS=1 just run window_custom_shaders`
   exercises the inline form of the same shaders.

For the operator's report, record the device, display backend, resolved target pair,
commands, resize action, and visible results of each scenario. The Vulkan pixel
test for managed indexed textures checks the independent round-trip oracle
`128 → approximately 0.21586 → 128` within two output codes and verifies tinted
alpha. It uses a readback attachment of the resolved sRGB format. Visual observations
cover the presentation path and follow the
[manual validation protocol](../../../CONTRIBUTING.md#manual-graphics-validation).

## Exercise rejection paths

```bash
VMNL_TEXTURE_COLOR=mismatch just run d2_textured_color
VMNL_SURFACE_COLOR_UNORM=1 just run d2_textured_color
```

- The first command declares linear source bytes for `Rgba8Srgb`. Pixel preparation
  returns `InvalidState` for the format/encoding conflict.
- The second command requests a BGRA8 or RGBA8 UNORM attachment with
  `SRGB_NON_LINEAR`. If the window resolves either pair, building a managed
  textured shape returns `UnsupportedManagedColorTarget` with that pair.
  When the surface offers neither eligible pair, window creation returns
  `SurfaceColorUnavailable`.
- Raw pipelines keep shader-defined output and the selected attachment's format
  conversion. On an UNORM target, the raw client controls any output encoding
  and compositing needed by its shader.

Source profiles and malformed files have their own
[PNG diagnostics](../reference/texture/png_decode.md#errors-panics-and-failure-conditions).
