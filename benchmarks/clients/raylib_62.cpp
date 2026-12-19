// SPDX-License-Identifier: MIT

#include "common.hpp"

#include <GL/gl.h>
#include <raylib.h>
#include <rlgl.h>

#include <array>
#include <cstdlib>
#include <string>
#include <thread>
#include <vector>

namespace {
constexpr int kWidth = 1280;
constexpr int kHeight = 720;

struct Point { float x; float y; };

std::vector<Point> make_vertices(std::size_t n) {
    std::vector<Point> vertices;
    vertices.reserve(n * 6);
    for (std::size_t i = 0; i < n; ++i) {
        const float x = rect_x(i);
        const float y = rect_y(i);
        for (Point p : std::array<Point, 6>{{
                 {x, y}, {x, y + 8.0F}, {x + 8.0F, y},
                 {x + 8.0F, y}, {x, y + 8.0F}, {x + 8.0F, y + 8.0F}}})
            vertices.push_back(p);
    }
    return vertices;
}

bool dimensions_ok() {
    return GetRenderWidth() == kWidth && GetRenderHeight() == kHeight;
}

void draw_scene(const BenchArgs& args, const std::vector<Point>& vertices,
                FrameTiming* timing = nullptr) {
    auto phase_start = monotonic_ns();
    ClearBackground(BLACK);
    if (timing != nullptr) timing->clear_ns = monotonic_ns() - phase_start;
    phase_start = monotonic_ns();
    rlDisableDepthTest();
    rlDisableDepthMask();
    rlDisableColorBlend();
    if (args.path == "object") {
        for (std::size_t i = 0; i < args.n; ++i)
            DrawRectangle(static_cast<int>(rect_x(i)), static_cast<int>(rect_y(i)), 8, 8, WHITE);
    } else if (!vertices.empty()) {
        // rlgl's texture id 0 selects its internal one-pixel white texture,
        // required by its default shader even for vertex-color-only geometry.
        rlSetTexture(0);
        rlBegin(RL_TRIANGLES);
        rlColor4ub(255, 255, 255, 255);
        for (const Point p : vertices) rlVertex2f(p.x, p.y);
        rlEnd();
    }
    if (timing != nullptr) timing->draw_ns = monotonic_ns() - phase_start;
}

bool frame(const BenchArgs& args, const std::vector<Point>& vertices, std::string& failure,
           FrameTiming* timing = nullptr) {
    if (WindowShouldClose()) { failure = "window closed"; return false; }
    if (IsWindowResized() || !dimensions_ok()) { failure = "framebuffer resize"; return false; }
    if (!IsWindowFocused()) { failure = "focus lost"; return false; }

    auto phase_start = monotonic_ns();
    BeginDrawing();
    if (timing != nullptr) timing->begin_ns = monotonic_ns() - phase_start;
    draw_scene(args, vertices, timing);
    phase_start = monotonic_ns();
    EndDrawing();
    if (timing != nullptr) timing->terminal_ns = monotonic_ns() - phase_start;
    if (IsWindowResized() || !dimensions_ok()) { failure = "framebuffer resize"; return false; }
    return true;
}

std::string gl_string(GLenum key) {
    const auto* value = glGetString(key);
    return value == nullptr ? "unavailable" : reinterpret_cast<const char*>(value);
}
} // namespace

int main(int argc, char** argv) {
    BenchArgs args;
    try { args = parse_args(argc, argv); }
    catch (const std::exception& error) { return report_invalid(error.what()); }

    const auto startup_begin = std::chrono::steady_clock::now();
    SetTraceLogLevel(LOG_NONE);
    SetConfigFlags(FLAG_VSYNC_HINT);
    InitWindow(kWidth, kHeight, "raylib 6.2 rect-grid-v1");
    if (!IsWindowReady()) return report_invalid("raylib window creation failed");
    SetExitKey(KEY_NULL);
    SetTargetFPS(0);
    SetWindowFocused();
    auto vertices = args.path == "batch" ? make_vertices(args.n) : std::vector<Point>{};
    const auto startup_ns = static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
        std::chrono::steady_clock::now() - startup_begin).count());
    if (!dimensions_ok()) return report_invalid("framebuffer is not 1280x720");
    const auto focus_deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (!IsWindowFocused() && std::chrono::steady_clock::now() < focus_deadline) {
        PollInputEvents();
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    if (!IsWindowFocused()) { CloseWindow(); return report_invalid("focus preflight timed out"); }

    const std::string renderer = gl_string(GL_RENDERER);
    const std::string gpu_name = gl_string(GL_VENDOR) + " / " + renderer;
    const char* wayland = std::getenv("WAYLAND_DISPLAY");
    const std::string backend = wayland == nullptr || *wayland == '\0'
        ? "X11 (GLFW platform requested; Xwayland expected)" : "unverified";
    std::string failure;
    std::uint32_t warmup_frames = 0;
    std::uint64_t warmup_ns = 0;
    if (!warm_up([&] { return frame(args, vertices, failure); }, warmup_frames, warmup_ns)) {
        CloseWindow();
        return report_invalid("warm-up: " + failure);
    }
    std::vector<FrameTiming> samples;
    if (!collect_samples([&](FrameTiming& timing) { return frame(args, vertices, failure, &timing); }, samples)) {
        CloseWindow();
        return report_invalid("measurement: " + failure);
    }
    if (!args.capture.empty()) {
        BeginDrawing();
        draw_scene(args, vertices);
        rlDrawRenderBatchActive();
        std::vector<std::uint8_t> pixels(kWidth * kHeight * 3);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glReadBuffer(GL_BACK);
        glReadPixels(0, 0, kWidth, kHeight, GL_RGB, GL_UNSIGNED_BYTE, pixels.data());
        EndDrawing();
        try { write_ppm(args.capture, flip_rgb_rows(std::move(pixels))); }
        catch (const std::exception& error) { CloseWindow(); return report_invalid(error.what()); }
    }
    const ApiScope scope{
        "event polling is internal to EndDrawing; no separate public call",
        "BeginDrawing",
        "ClearBackground",
        args.path == "object" ? "N DrawRectangle calls" : "rlBegin/rlVertex2f/rlEnd batch stream",
        "EndDrawing (batch flush, swap, pacing and event polling are combined)"};
    print_result(args, "raylib-6.2", gpu_name, "OpenGL", backend,
                 "VSync requested with FLAG_VSYNC_HINT; effective interval unverified",
                 startup_ns, warmup_frames, warmup_ns, samples, scope);
    CloseWindow();
    return 0;
}
