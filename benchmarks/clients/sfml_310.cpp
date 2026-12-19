// SPDX-License-Identifier: MIT

#include "common.hpp"

#include <SFML/Graphics.hpp>
#include <SFML/OpenGL.hpp>

#include <array>
#include <chrono>
#include <cstdint>
#include <string>
#include <thread>
#include <vector>

namespace {
constexpr unsigned kWidth = 1280;
constexpr unsigned kHeight = 720;

bool check_events(sf::RenderWindow& window, std::string& failure, FrameTiming* timing = nullptr) {
    const auto event_start = monotonic_ns();
    while (const auto event = window.pollEvent()) {
        if (event->is<sf::Event::Closed>()) { failure = "window closed"; return false; }
        if (event->is<sf::Event::FocusLost>()) { failure = "focus lost"; return false; }
        if (event->is<sf::Event::Resized>()) { failure = "resize event"; return false; }
    }
    if (timing != nullptr) timing->events_ns += monotonic_ns() - event_start;
    if (window.getSize() != sf::Vector2u{kWidth, kHeight}) {
        failure = "window size changed";
        return false;
    }
    if (!window.hasFocus()) { failure = "window is not focused"; return false; }
    return true;
}

bool frame(const BenchArgs& args, sf::RenderWindow& window,
           const std::vector<sf::RectangleShape>& shapes,
           const sf::VertexArray& triangles, std::string& failure,
           FrameTiming* timing = nullptr) {
    if (!check_events(window, failure, timing)) return false;
    auto phase_start = monotonic_ns();
    window.clear(sf::Color::Black);
    if (timing != nullptr) timing->clear_ns = monotonic_ns() - phase_start;
    phase_start = monotonic_ns();
    sf::RenderStates states;
    states.blendMode = sf::BlendNone;
    if (args.path == "object") {
        for (const auto& shape : shapes) window.draw(shape, states);
    } else if (args.n != 0) {
        window.draw(triangles, states);
    }
    if (timing != nullptr) timing->draw_ns = monotonic_ns() - phase_start;
    phase_start = monotonic_ns();
    window.display();
    if (timing != nullptr) timing->terminal_ns = monotonic_ns() - phase_start;
    return check_events(window, failure, timing);
}

void draw_scene(const BenchArgs& args, sf::RenderWindow& window,
                const std::vector<sf::RectangleShape>& shapes,
                const sf::VertexArray& triangles) {
    window.clear(sf::Color::Black);
    sf::RenderStates states;
    states.blendMode = sf::BlendNone;
    if (args.path == "object") {
        for (const auto& shape : shapes) window.draw(shape, states);
    } else if (args.n != 0) {
        window.draw(triangles, states);
    }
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
    sf::RenderWindow window(sf::VideoMode({kWidth, kHeight}), "SFML 3.1.0 rect-grid-v1");
    if (!window.isOpen()) return report_invalid("SFML window creation failed");
    window.setVerticalSyncEnabled(true);
    window.setFramerateLimit(0);
    window.requestFocus();
    sf::View view;
    view.setCenter({640.0F, 360.0F});
    view.setSize({1280.0F, 720.0F});
    window.setView(view);

    std::vector<sf::RectangleShape> shapes;
    if (args.path == "object") {
        shapes.reserve(args.n);
        for (std::size_t i = 0; i < args.n; ++i) {
            sf::RectangleShape shape({8.0F, 8.0F});
            shape.setPosition({rect_x(i), rect_y(i)});
            shape.setFillColor(sf::Color::White);
            shapes.push_back(std::move(shape));
        }
    }
    sf::VertexArray triangles(sf::PrimitiveType::Triangles, args.n * 6);
    if (args.path == "batch") {
        std::size_t vertex = 0;
        for (std::size_t i = 0; i < args.n; ++i) {
            const float x = rect_x(i), y = rect_y(i);
            for (const sf::Vector2f p : std::array<sf::Vector2f, 6>{{
                     {x, y}, {x + 8.0F, y}, {x + 8.0F, y + 8.0F},
                     {x, y}, {x + 8.0F, y + 8.0F}, {x, y + 8.0F}}})
                triangles[vertex++] = sf::Vertex{p, sf::Color::White, {0.0F, 0.0F}};
        }
    }
    const auto startup_ns = static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
        std::chrono::steady_clock::now() - startup_begin).count());
    if (window.getSize() != sf::Vector2u{kWidth, kHeight}) return report_invalid("framebuffer/window is not 1280x720");
    const auto focus_deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (!window.hasFocus() && std::chrono::steady_clock::now() < focus_deadline) {
        while (window.pollEvent()) {}
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    if (!window.hasFocus()) { window.close(); return report_invalid("focus preflight timed out"); }
    while (const auto event = window.pollEvent()) {
        if (event->is<sf::Event::Closed>()) { window.close(); return report_invalid("window closed during startup"); }
        if (const auto* resized = event->getIf<sf::Event::Resized>()) {
            if (resized->size != sf::Vector2u{kWidth, kHeight}) {
                window.close();
                return report_invalid("window size changed during startup");
            }
        }
    }
    const std::string renderer = gl_string(GL_RENDERER);
    const std::string gpu_name = gl_string(GL_VENDOR) + " / " + renderer;
    std::string failure;
    std::uint32_t warmup_frames = 0;
    std::uint64_t warmup_ns = 0;
    if (!warm_up([&] { return frame(args, window, shapes, triangles, failure); }, warmup_frames, warmup_ns))
        return report_invalid("warm-up: " + failure);
    std::vector<FrameTiming> samples;
    if (!collect_samples([&](FrameTiming& timing) {
            return frame(args, window, shapes, triangles, failure, &timing);
        }, samples))
        return report_invalid("measurement: " + failure);
    if (!args.capture.empty()) {
        if (!window.setActive(true)) { window.close(); return report_invalid("could not activate SFML context for capture"); }
        draw_scene(args, window, shapes, triangles);
        std::vector<std::uint8_t> pixels(kWidth * kHeight * 3);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glReadBuffer(GL_BACK);
        glReadPixels(0, 0, static_cast<GLsizei>(kWidth), static_cast<GLsizei>(kHeight),
                     GL_RGB, GL_UNSIGNED_BYTE, pixels.data());
        window.display();
        try { write_ppm(args.capture, flip_rgb_rows(std::move(pixels))); }
        catch (const std::exception& error) { window.close(); return report_invalid(error.what()); }
    }
    const ApiScope scope{
        "RenderWindow::pollEvent before and after drawing",
        "no separate frame-begin call",
        "RenderTarget::clear",
        args.path == "object" ? "N RenderTarget::draw(shape) calls" : "one RenderTarget::draw(VertexArray) call",
        "RenderWindow::display"};
    print_result(args, "sfml-3.1.0", gpu_name, "OpenGL", "X11 (SFML built with X11)",
                 "VSync requested with setVerticalSyncEnabled(true); effective interval unverified",
                 startup_ns, warmup_frames, warmup_ns, samples, scope);
    window.close();
    return 0;
}
