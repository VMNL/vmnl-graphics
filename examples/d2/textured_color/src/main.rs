// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Compare straight and premultiplied textures and exercise the managed target contract.

use vmnl_graphics::{
    common::Rgba,
    d2::{Shape, TexturedShape, TexturedVertex2D, Vector2f},
    texture::{
        AlphaMode, ColorEncoding, PixelSource, Sampler, SamplerConfig, Texture2D, TextureFormat,
    },
    ColorFormat, Context, Key, SurfaceColorConfig, SurfaceColorPair, SurfaceColorSpace,
    VMNLErrorKind, VMNLResult, Window,
};

fn panel(
    context: &Context,
    window: &Window,
    sampler: &Sampler,
    left: f32,
    source: PixelSource<'_>,
) -> VMNLResult<TexturedShape> {
    let (format, encoding, alpha) = (source.format(), source.encoding(), source.alpha_mode());
    let texture = Texture2D::from_pixels(context, source).build()?;
    let vertex = |x, y, uv| TexturedVertex2D {
        position: Vector2f { x, y },
        color: Rgba::WHITE,
        uv,
    };
    let shape = Shape::indexed_textured(
        [
            vertex(left, 50.0, [0.0, 0.0]),
            vertex(left + 240.0, 50.0, [1.0, 0.0]),
            vertex(left, 290.0, [0.0, 1.0]),
            vertex(left + 240.0, 290.0, [1.0, 1.0]),
        ],
        [0, 1, 2, 2, 1, 3],
        &texture.view(),
    )
    .sampler(sampler)
    .modulation_encoding(ColorEncoding::Linear)
    .tint([224, 160, 255, 192])
    .build(window)?;
    let blend = shape.color_blend_config();
    println!(
        "Panel at x={left}. Texture {format:?}, RGB {encoding:?}, alpha {alpha:?}, modulation {:?}, blend RGB {:?} / {:?}, alpha {:?} / {:?}",
        shape.modulation_encoding(),
        blend.color_source_factor(),
        blend.color_destination_factor(),
        blend.alpha_source_factor(),
        blend.alpha_destination_factor()
    );
    Ok(shape)
}

fn main() -> VMNLResult<()> {
    let (format, encoding, premultiplied_rgb) = match std::env::var("VMNL_TEXTURE_COLOR").as_deref()
    {
        Ok("srgb") | Err(std::env::VarError::NotPresent) => {
            (TextureFormat::Rgba8Srgb, ColorEncoding::Srgb, 188)
        }
        Ok("linear") => (TextureFormat::Rgba8Unorm, ColorEncoding::Linear, 128),
        Ok("mismatch") => (TextureFormat::Rgba8Srgb, ColorEncoding::Linear, 188),
        _ => {
            return Err(vmnl_graphics::VMNLError::new(VMNLErrorKind::InvalidState(
                "VMNL_TEXTURE_COLOR must be srgb, linear, or mismatch".into(),
            )));
        }
    };
    let context = Context::new()?;
    let space = SurfaceColorSpace::SRGB_NON_LINEAR;
    let formats = if std::env::var_os("VMNL_SURFACE_COLOR_UNORM").is_some() {
        [ColorFormat::B8G8R8A8_UNORM, ColorFormat::R8G8B8A8_UNORM]
    } else {
        [ColorFormat::B8G8R8A8_SRGB, ColorFormat::R8G8B8A8_SRGB]
    };
    let target =
        SurfaceColorConfig::prefer(formats.map(|format| SurfaceColorPair::new(format, space)))?;
    let mut window = Window::builder()
        .size(640, 340)
        .title("Textured 2D | straight (left), premultiplied (right)")
        .surface_color(target)
        .build(&context)?;
    let pair = window.surface_color_info().pair();
    println!(
        "Target {} / {}. Resize and compare the panels. Escape closes.",
        pair.format(),
        pair.color_space()
    );

    let sampler = Sampler::builder(&context)
        .config(SamplerConfig::nearest())
        .build()?;
    let straight = [
        255, 0, 0, 128, 0, 255, 0, 128, 0, 0, 255, 128, 255, 255, 255, 128,
    ];
    // Half intensity is approximately byte 188 in sRGB or byte 128 in linear UNORM.
    let p = premultiplied_rgb;
    let premultiplied = [p, 0, 0, 128, 0, p, 0, 128, 0, 0, p, 128, p, p, p, 128];
    let straight = PixelSource::new(2, 2, format, &straight)?
        .with_encoding(encoding)
        .with_alpha_mode(AlphaMode::Straight);
    let premultiplied = PixelSource::new(2, 2, format, &premultiplied)?
        .with_encoding(encoding)
        .with_alpha_mode(AlphaMode::Premultiplied);
    let left = panel(&context, &window, &sampler, 50.0, straight)?;
    let right = panel(&context, &window, &sampler, 350.0, premultiplied)?;
    let backdrop = Shape::rect(580.0, 120.0)
        .position(30.0, 170.0)
        .color([255, 255, 255, 255])
        .build(&context)?;

    while window.is_open() {
        for _ in window.poll_events() {}
        if window.input().keyboard().is_pressed(Key::Escape) {
            break;
        }
        match window
            .render()
            .draw2d([&backdrop])
            .draw2d([&left, &right])
            .submit()
        {
            Err(error) if matches!(error.kind(), VMNLErrorKind::VulkanOutOfDate) => (),
            result => result?,
        }
    }
    Ok(())
}
