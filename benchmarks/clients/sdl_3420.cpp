// SPDX-License-Identifier: MIT

#include "common.hpp"

#include <SDL3/SDL.h>
#include <SDL3/SDL_vulkan.h>
#include <vulkan/vulkan.h>

#include <array>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

namespace {
constexpr int kWidth = 1280;
constexpr int kHeight = 720;

std::vector<SDL_Vertex> make_vertices(std::size_t n) {
    std::vector<SDL_Vertex> vertices;
    vertices.reserve(n * 6);
    for (std::size_t i = 0; i < n; ++i) {
        const float x = rect_x(i), y = rect_y(i);
        for (const SDL_FPoint p : std::array<SDL_FPoint, 6>{{
                 {x, y}, {x + 8.0F, y}, {x + 8.0F, y + 8.0F},
                 {x, y}, {x + 8.0F, y + 8.0F}, {x, y + 8.0F}}})
            vertices.push_back(SDL_Vertex{p, {1.0F, 1.0F, 1.0F, 1.0F}, {0.0F, 0.0F}});
    }
    return vertices;
}

bool output_size_ok(SDL_Renderer* renderer) {
    int width = 0, height = 0;
    return SDL_GetRenderOutputSize(renderer, &width, &height) && width == kWidth && height == kHeight;
}

bool check_events(SDL_Window* window, SDL_Renderer* renderer, std::string& failure,
                  FrameTiming* timing = nullptr) {
    const auto event_start = monotonic_ns();
    SDL_Event event;
    const Uint32 window_id = SDL_GetWindowID(window);
    while (SDL_PollEvent(&event)) {
        if (event.type == SDL_EVENT_QUIT) { failure = "quit event"; return false; }
        if (event.type == SDL_EVENT_WINDOW_FOCUS_LOST && event.window.windowID == window_id) {
            failure = "focus lost";
            return false;
        }
        if ((event.type == SDL_EVENT_WINDOW_RESIZED || event.type == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED)
            && event.window.windowID == window_id) {
            failure = "resize event";
            return false;
        }
        if (event.type == SDL_EVENT_RENDER_DEVICE_RESET || event.type == SDL_EVENT_RENDER_DEVICE_LOST
            || event.type == SDL_EVENT_RENDER_TARGETS_RESET) {
            failure = "renderer device reset/lost";
            return false;
        }
    }
    if (timing != nullptr) timing->events_ns += monotonic_ns() - event_start;
    if ((SDL_GetWindowFlags(window) & SDL_WINDOW_INPUT_FOCUS) == 0) {
        failure = "window is not focused";
        return false;
    }
    if (!output_size_ok(renderer)) { failure = "renderer output resize"; return false; }
    return true;
}

bool draw_scene(const BenchArgs& args, SDL_Renderer* renderer,
                const std::vector<SDL_Vertex>& vertices, std::string& failure,
                FrameTiming* timing = nullptr) {
    auto phase_start = monotonic_ns();
    if (!SDL_SetRenderDrawColor(renderer, 0, 0, 0, 255) || !SDL_RenderClear(renderer)) {
        failure = std::string("clear failed: ") + SDL_GetError();
        return false;
    }
    if (timing != nullptr) timing->clear_ns = monotonic_ns() - phase_start;
    phase_start = monotonic_ns();
    if (args.path == "object" && args.n != 0) {
        if (!SDL_SetRenderDrawColor(renderer, 255, 255, 255, 255)) {
            failure = std::string("set draw color failed: ") + SDL_GetError();
            return false;
        }
        for (std::size_t i = 0; i < args.n; ++i) {
            SDL_FRect rect{rect_x(i), rect_y(i), 8.0F, 8.0F};
            if (!SDL_RenderFillRect(renderer, &rect)) {
                failure = std::string("fill rect failed: ") + SDL_GetError();
                return false;
            }
        }
    } else if (args.path == "batch" && !vertices.empty()
               && !SDL_RenderGeometry(renderer, nullptr, vertices.data(), static_cast<int>(vertices.size()), nullptr, 0)) {
        failure = std::string("geometry draw failed: ") + SDL_GetError();
        return false;
    }
    if (timing != nullptr) timing->draw_ns = monotonic_ns() - phase_start;
    return true;
}

bool frame(const BenchArgs& args, SDL_Window* window, SDL_Renderer* renderer,
           const std::vector<SDL_Vertex>& vertices, std::string& failure,
           FrameTiming* timing = nullptr) {
    if (!check_events(window, renderer, failure, timing)) return false;
    if (!draw_scene(args, renderer, vertices, failure, timing)) return false;
    const auto phase_start = monotonic_ns();
    if (!SDL_RenderPresent(renderer)) {
        failure = std::string("present failed: ") + SDL_GetError();
        return false;
    }
    if (timing != nullptr) timing->terminal_ns = monotonic_ns() - phase_start;
    return check_events(window, renderer, failure, timing);
}

std::string actual_gpu(SDL_Renderer* renderer) {
    const SDL_PropertiesID properties = SDL_GetRendererProperties(renderer);
    if (properties == 0) return "unreported";
    const auto physical = static_cast<VkPhysicalDevice>(SDL_GetPointerProperty(
        properties, SDL_PROP_RENDERER_VULKAN_PHYSICAL_DEVICE_POINTER, nullptr));
    if (physical == VK_NULL_HANDLE) return "unreported";
    const auto instance = static_cast<VkInstance>(SDL_GetPointerProperty(
        properties, SDL_PROP_RENDERER_VULKAN_INSTANCE_POINTER, nullptr));
    auto get_proc_addr = reinterpret_cast<PFN_vkGetInstanceProcAddr>(SDL_Vulkan_GetVkGetInstanceProcAddr());
    if (instance == VK_NULL_HANDLE || get_proc_addr == nullptr) return "unreported";
    auto get_properties = reinterpret_cast<PFN_vkGetPhysicalDeviceProperties>(
        get_proc_addr(instance, "vkGetPhysicalDeviceProperties"));
    if (get_properties == nullptr) return "unreported";
    VkPhysicalDeviceProperties device{};
    get_properties(physical, &device);
    return std::string(device.deviceName) + " [vendor=" + std::to_string(device.vendorID)
         + ",device=" + std::to_string(device.deviceID) + "]";
}
} // namespace

int main(int argc, char** argv) {
    BenchArgs args;
    try { args = parse_args(argc, argv); }
    catch (const std::exception& error) { return report_invalid(error.what()); }
    if (!SDL_Init(SDL_INIT_VIDEO)) return report_invalid(std::string("SDL_Init failed: ") + SDL_GetError());

    const auto startup_begin = std::chrono::steady_clock::now();
    SDL_Window* window = SDL_CreateWindow("SDL 3.4.20 rect-grid-v1", kWidth, kHeight, SDL_WINDOW_VULKAN);
    if (window == nullptr) { const std::string error = SDL_GetError(); SDL_Quit(); return report_invalid("window creation failed: " + error); }
    SDL_Renderer* renderer = SDL_CreateRenderer(window, "vulkan");
    if (renderer == nullptr) { const std::string error = SDL_GetError(); SDL_DestroyWindow(window); SDL_Quit(); return report_invalid("Vulkan renderer creation failed: " + error); }
    if (!SDL_SetRenderVSync(renderer, 1)) {
        const std::string error = SDL_GetError();
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("SDL renderer does not support VSync interval 1: " + error);
    }
    int observed_vsync = -1;
    if (!SDL_GetRenderVSync(renderer, &observed_vsync) || observed_vsync != 1) {
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("SDL renderer did not resolve VSync interval 1");
    }
    if (!SDL_SetRenderDrawBlendMode(renderer, SDL_BLENDMODE_NONE)) {
        const std::string error = SDL_GetError();
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("could not disable blending: " + error);
    }
    SDL_RaiseWindow(window);
    const auto vertices = args.path == "batch" ? make_vertices(args.n) : std::vector<SDL_Vertex>{};
    const auto startup_ns = static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
        std::chrono::steady_clock::now() - startup_begin).count());
    if (!output_size_ok(renderer)) {
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("renderer output is not 1280x720");
    }
    const char* driver = SDL_GetCurrentVideoDriver();
    const char* renderer_name = SDL_GetRendererName(renderer);
    const std::string backend = driver == nullptr ? "unreported" : driver;
    const std::string actual_renderer = renderer_name == nullptr ? "unreported" : renderer_name;
    const std::string gpu_name = actual_gpu(renderer);
    const auto focus_deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while ((SDL_GetWindowFlags(window) & SDL_WINDOW_INPUT_FOCUS) == 0
           && std::chrono::steady_clock::now() < focus_deadline) {
        SDL_Event event;
        while (SDL_PollEvent(&event)) {}
        SDL_Delay(10);
    }
    if ((SDL_GetWindowFlags(window) & SDL_WINDOW_INPUT_FOCUS) == 0) {
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("focus preflight timed out");
    }
    SDL_Event startup_event;
    const Uint32 window_id = SDL_GetWindowID(window);
    while (SDL_PollEvent(&startup_event)) {
        if (startup_event.type == SDL_EVENT_QUIT) {
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid("quit during startup");
        }
        if ((startup_event.type == SDL_EVENT_WINDOW_RESIZED
             || startup_event.type == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED)
            && startup_event.window.windowID == window_id && !output_size_ok(renderer)) {
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid("renderer output changed during startup");
        }
    }
    std::string failure;
    std::uint32_t warmup_frames = 0;
    std::uint64_t warmup_ns = 0;
    if (!warm_up([&] { return frame(args, window, renderer, vertices, failure); }, warmup_frames, warmup_ns)) {
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("warm-up: " + failure);
    }
    std::vector<FrameTiming> samples;
    if (!collect_samples([&](FrameTiming& timing) {
            return frame(args, window, renderer, vertices, failure, &timing);
        }, samples)) {
        SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
        return report_invalid("measurement: " + failure);
    }
    if (!args.capture.empty()) {
        if (!draw_scene(args, renderer, vertices, failure)) {
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid("capture render failed: " + failure);
        }
        SDL_Surface* raw = SDL_RenderReadPixels(renderer, nullptr);
        SDL_Surface* rgb = raw == nullptr ? nullptr : SDL_ConvertSurface(raw, SDL_PIXELFORMAT_RGB24);
        if (raw != nullptr) SDL_DestroySurface(raw);
        if (rgb == nullptr || rgb->w != kWidth || rgb->h != kHeight || rgb->pitch < kWidth * 3) {
            if (rgb != nullptr) SDL_DestroySurface(rgb);
            const std::string error = SDL_GetError();
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid("capture readback failed: " + error);
        }
        std::vector<std::uint8_t> pixels(kWidth * kHeight * 3);
        for (int row = 0; row < kHeight; ++row)
            std::memcpy(pixels.data() + static_cast<std::size_t>(row * kWidth * 3),
                        static_cast<const std::uint8_t*>(rgb->pixels) + row * rgb->pitch,
                        static_cast<std::size_t>(kWidth * 3));
        SDL_DestroySurface(rgb);
        try { write_ppm(args.capture, pixels); }
        catch (const std::exception& error) {
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid(error.what());
        }
        if (!SDL_RenderPresent(renderer)) {
            const std::string error = SDL_GetError();
            SDL_DestroyRenderer(renderer); SDL_DestroyWindow(window); SDL_Quit();
            return report_invalid("capture present failed: " + error);
        }
    }
    const ApiScope scope{
        "SDL_PollEvent before and after drawing",
        "no separate frame-begin call",
        "SDL_SetRenderDrawColor + SDL_RenderClear",
        args.path == "object" ? "N SDL_RenderFillRect calls" : "one SDL_RenderGeometry call",
        "SDL_RenderPresent"};
    print_result(args, "sdl-3.4.20", gpu_name, actual_renderer, backend,
                 "SDL_GetRenderVSync=1", startup_ns, warmup_frames, warmup_ns, samples,
                 scope);
    SDL_DestroyRenderer(renderer);
    SDL_DestroyWindow(window);
    SDL_Quit();
    return 0;
}
