// SPDX-FileCopyrightText: 2026 Nathan Flachat
// SPDX-License-Identifier: MIT

//! VMNL 0.1.0 rect-grid-v1 client; copied unchanged into the isolated tag worktree.

use std::{
    env,
    time::{Duration, Instant},
};
use vmnl_graphics::{common::Rgba, d2::Shape, raw, EventKind, PresentMode, VMNLResult, Window};

const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 720.0;
const GLFW_PLATFORM: i32 = 0x0005_0003;
const GLFW_PLATFORM_X11: i32 = 0x0006_0004;
const VERT: &str = r#"
#version 450
layout(location = 0) in vec2 position;
layout(location = 0) out vec4 color;
void main() { gl_Position = vec4(position, 0.0, 1.0); color = vec4(1.0); }
"#;

unsafe extern "C" {
    fn glfwInitHint(hint: i32, value: i32);
    fn glfwGetPlatform() -> i32;
}
const FRAG: &str = r#"
#version 450
layout(location = 0) in vec4 color;
layout(location = 0) out vec4 out_color;
void main() { out_color = color; }
"#;

#[repr(C)]
#[derive(Clone, Copy, raw::Vertex, raw::Pod, raw::Zeroable)]
struct Vertex {
    #[format(R32G32_SFLOAT)]
    position: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Object,
    Batch,
}

#[derive(Default)]
struct FrameTiming {
    loop_ns: u128,
    events_ns: u128,
    begin_ns: u128,
    clear_ns: u128,
    draw_ns: u128,
    terminal_ns: u128,
}

fn arguments() -> Result<(usize, Path), String> {
    let mut n = None;
    let mut path = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {arg}"))?;
        match arg.as_str() {
            "--n" => {
                n = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| "invalid --n".to_owned())?,
                )
            }
            "--path" => {
                path = Some(match value.as_str() {
                    "object" => Path::Object,
                    "batch" => Path::Batch,
                    _ => return Err("--path must be object or batch".to_owned()),
                })
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    let n = n.ok_or_else(|| "required argument --n".to_owned())?;
    if ![0, 1, 256, 4096].contains(&n) {
        return Err("--n must be 0, 1, 256, or 4096".into());
    }
    Ok((
        n,
        path.ok_or_else(|| "required argument --path".to_owned())?,
    ))
}

fn build_batch(
    n: usize,
    context: &vmnl_graphics::Context,
    window: &Window,
) -> VMNLResult<Option<(raw::Pipeline<Vertex>, raw::Geometry<Vertex>)>> {
    if n == 0 {
        return Ok(None);
    }
    let mut vertices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let x = 16.0 + 10.0 * (i % 64) as f32;
        let y = 16.0 + 10.0 * (i / 64) as f32;
        let left = 2.0 * x / WIDTH - 1.0;
        let right = 2.0 * (x + 8.0) / WIDTH - 1.0;
        let top = 2.0 * y / HEIGHT - 1.0;
        let bottom = 2.0 * (y + 8.0) / HEIGHT - 1.0;
        for position in [
            [left, top],
            [right, top],
            [right, bottom],
            [left, top],
            [right, bottom],
            [left, bottom],
        ] {
            vertices.push(Vertex { position });
        }
    }
    let pipeline = raw::Pipeline::<Vertex>::builder()
        .vertex_shader(raw::ShaderSource::Src(VERT.into()))
        .fragment_shader(raw::ShaderSource::Src(FRAG.into()))
        .topology(raw::PrimitiveTopology::TriangleList)
        .blend_mode(raw::BlendMode::Opaque)
        .depth(raw::DepthState::Disabled)
        .build(window)?;
    let geometry = raw::Geometry::builder(vertices).build(context)?;
    Ok(Some((pipeline, geometry)))
}

fn render(
    window: &mut Window,
    path: Path,
    shapes: &[Shape],
    batch: Option<&(raw::Pipeline<Vertex>, raw::Geometry<Vertex>)>,
    timing: &mut FrameTiming,
) -> VMNLResult<()> {
    let started = Instant::now();
    let mut frame = window.render();
    timing.begin_ns = started.elapsed().as_nanos();
    let started = Instant::now();
    match path {
        Path::Object => {
            for shape in shapes {
                frame = frame.draw2d([shape]);
            }
        }
        Path::Batch => {
            if let Some((pipeline, geometry)) = batch {
                frame = frame.draw_raw_2d(pipeline, [geometry]);
            }
        }
    }
    timing.draw_ns = started.elapsed().as_nanos();
    let started = Instant::now();
    frame.submit()?;
    timing.terminal_ns = started.elapsed().as_nanos();
    Ok(())
}

fn main() -> VMNLResult<()> {
    let (n, path) = arguments().map_err(|e| {
        eprintln!("{e}");
        vmnl_graphics::VMNLError::new(vmnl_graphics::VMNLErrorKind::InvalidState(e))
    })?;
    let startup = Instant::now();
    // SAFETY: this is the client process's first GLFW operation and runs on the main thread.
    // Selecting X11 here makes the VMNL window backend match pinned SFML on this host.
    unsafe { glfwInitHint(GLFW_PLATFORM, GLFW_PLATFORM_X11) };
    let context = vmnl_graphics::Context::new()?;
    // SAFETY: Context::new initializes GLFW before this query, which is main-thread only.
    if unsafe { glfwGetPlatform() } != GLFW_PLATFORM_X11 {
        eprintln!("GLFW did not select the requested X11 platform");
        std::process::exit(2);
    }
    let mut window = Window::builder()
        .title("VMNL rect-grid-v1")
        .size(1280, 720)
        .set_clear_color(Rgba::rgb(0, 0, 0))
        .present_mode(PresentMode::Fifo)
        .build(&context)?;
    window.focus();
    let mut shapes = Vec::with_capacity(n);
    if path == Path::Object {
        for i in 0..n {
            shapes.push(
                Shape::rect(8.0, 8.0)
                    .position(16.0 + 10.0 * (i % 64) as f32, 16.0 + 10.0 * (i / 64) as f32)
                    .color(Rgba::rgb(255, 255, 255))
                    .build(&context)?,
            );
        }
    }
    let batch = if path == Path::Batch {
        build_batch(n, &context, &window)?
    } else {
        None
    };
    let startup_ns = startup.elapsed().as_nanos();
    let framebuffer = window.get_framebuffer_size();
    if framebuffer != (1280, 720) {
        eprintln!("invalid framebuffer size: {framebuffer:?}");
        std::process::exit(2);
    }
    let focus_deadline = Instant::now() + Duration::from_secs(5);
    while !window.is_focused() && Instant::now() < focus_deadline {
        window.focus();
        let _ = window.poll_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    if !window.is_focused() {
        eprintln!("invalid launch: focus preflight timed out");
        std::process::exit(3);
    }
    eprintln!("ready protocol=rect-grid-v1 client=vmnl-0.1.0 gpu={:?} framebuffer={framebuffer:?} startup_ns={startup_ns} present_requested=Fifo path={path:?} n={n}", context.device_name());

    let warmup_started = Instant::now();
    let mut warmup_frames = 0_u32;
    while warmup_frames < 120 || warmup_started.elapsed() < Duration::from_secs(3) {
        let events = window.poll_events();
        if events.iter().any(|event| {
            matches!(
                event.kind(),
                EventKind::FocusLost
                    | EventKind::Resized { .. }
                    | EventKind::FramebufferResized { .. }
            )
        }) {
            eprintln!("invalid launch: focus loss or resize during warm-up");
            std::process::exit(3);
        }
        if !window.is_focused() {
            eprintln!("invalid launch: focus lost during warm-up");
            std::process::exit(3);
        }
        render(
            &mut window,
            path,
            &shapes,
            batch.as_ref(),
            &mut FrameTiming::default(),
        )?;
        warmup_frames += 1;
    }
    let warmup_ns = warmup_started.elapsed().as_nanos();

    let mut samples = Vec::with_capacity(600);
    for _ in 0..600 {
        let started = Instant::now();
        let mut timing = FrameTiming::default();
        let event_started = Instant::now();
        let events = window.poll_events();
        timing.events_ns = event_started.elapsed().as_nanos();
        if events.iter().any(|event| {
            matches!(
                event.kind(),
                EventKind::FocusLost
                    | EventKind::Resized { .. }
                    | EventKind::FramebufferResized { .. }
            )
        }) {
            eprintln!("invalid launch: focus loss or resize during measurement");
            std::process::exit(3);
        }
        if !window.is_focused() {
            eprintln!("invalid launch: focus lost during measurement");
            std::process::exit(3);
        }
        render(&mut window, path, &shapes, batch.as_ref(), &mut timing)?;
        timing.loop_ns = started.elapsed().as_nanos();
        samples.push(timing);
    }
    let samples_ns = |field: fn(&FrameTiming) -> u128| {
        samples
            .iter()
            .map(|sample| field(sample).to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    println!("{{\"schema_version\":1,\"protocol\":\"rect-grid-v1\",\"client\":\"vmnl-0.1.0\",\"path\":\"{}\",\"n\":{},\"gpu_name\":{},\"renderer\":\"Vulkan\",\"window_backend\":\"X11 (GLFW_PLATFORM_X11 requested and glfwGetPlatform verified)\",\"focus_validated\":true,\"framebuffer\":[{},{}],\"present_requested\":\"Fifo\",\"present_observed\":\"Fifo requested; resolved swapchain mode unavailable\",\"startup_ns\":{},\"resource_creation_in_startup\":true,\"warmup_frames\":{},\"warmup_ns\":{},\"sample_count\":600,\"samples_ns\":[{}],\"api_timing_ns\":{{\"events\":[{}],\"begin\":[{}],\"clear\":[{}],\"draw\":[{}],\"terminal\":[{}]}},\"api_scope\":{{\"events\":\"Window::poll_events\",\"begin\":\"Window::render (frame acquisition)\",\"clear\":\"implicit Vulkan render pass clear; not separately timed\",\"draw\":\"draw2d/draw_raw_2d calls summed per frame\",\"terminal\":\"FrameRenderer::submit (command submission and presentation, indivisible)\"}}}}",
        if path == Path::Object { "object" } else { "batch" }, n,
        serde_free_json_string(context.device_name()), framebuffer.0, framebuffer.1,
        startup_ns, warmup_frames, warmup_ns,
        samples_ns(|sample| sample.loop_ns),
        samples_ns(|sample| sample.events_ns), samples_ns(|sample| sample.begin_ns),
        samples_ns(|sample| sample.clear_ns), samples_ns(|sample| sample.draw_ns),
        samples_ns(|sample| sample.terminal_ns));
    Ok(())
}

fn serde_free_json_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}
