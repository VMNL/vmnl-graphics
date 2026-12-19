// SPDX-License-Identifier: MIT

#pragma once

#include <chrono>
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

struct BenchArgs {
    std::size_t n{};
    std::string path;
    std::string capture;
};

struct FrameTiming {
    std::uint64_t loop_ns{};
    std::uint64_t events_ns{};
    std::uint64_t begin_ns{};
    std::uint64_t clear_ns{};
    std::uint64_t draw_ns{};
    std::uint64_t terminal_ns{};
};

struct ApiScope {
    std::string events;
    std::string begin;
    std::string clear;
    std::string draw;
    std::string terminal;
};

inline BenchArgs parse_args(int argc, char** argv) {
    BenchArgs args;
    bool has_n = false;
    for (int i = 1; i < argc; ++i) {
        const std::string key = argv[i];
        if (i + 1 >= argc) throw std::runtime_error("missing value for " + key);
        const std::string value = argv[++i];
        if (key == "--n") {
            args.n = std::stoul(value);
            has_n = true;
        } else if (key == "--path") {
            args.path = value;
        } else if (key == "--capture") {
            args.capture = value;
        } else {
            throw std::runtime_error("unknown option: " + key);
        }
    }
    if (!has_n || (args.n != 0 && args.n != 1 && args.n != 256 && args.n != 4096))
        throw std::runtime_error("--n must be 0, 1, 256, or 4096");
    if (args.path != "object" && args.path != "batch")
        throw std::runtime_error("--path must be object or batch");
    return args;
}

inline std::vector<std::uint8_t> flip_rgb_rows(std::vector<std::uint8_t> pixels,
                                               std::size_t width = 1280,
                                               std::size_t height = 720) {
    const std::size_t stride = width * 3;
    if (pixels.size() != stride * height) throw std::runtime_error("invalid RGB capture size");
    for (std::size_t y = 0; y < height / 2; ++y) {
        auto top = pixels.begin() + static_cast<std::ptrdiff_t>(y * stride);
        auto bottom = pixels.begin() + static_cast<std::ptrdiff_t>((height - 1 - y) * stride);
        std::swap_ranges(top, top + static_cast<std::ptrdiff_t>(stride), bottom);
    }
    return pixels;
}

inline void write_ppm(const std::string& path, const std::vector<std::uint8_t>& pixels) {
    if (path.empty() || pixels.size() != 1280U * 720U * 3U)
        throw std::runtime_error("invalid PPM destination or RGB payload");
    std::ofstream image(path, std::ios::binary);
    if (!image) throw std::runtime_error("cannot open PPM destination: " + path);
    image << "P6\n1280 720\n255\n";
    image.write(reinterpret_cast<const char*>(pixels.data()), static_cast<std::streamsize>(pixels.size()));
    if (!image) throw std::runtime_error("failed writing PPM image: " + path);
}

inline std::uint64_t monotonic_ns() {
    return static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
        std::chrono::steady_clock::now().time_since_epoch()).count());
}

inline int report_invalid(const std::string& reason) {
    std::cerr << "invalid launch: " << reason << '\n';
    return 3;
}

inline std::string json_string(const std::string& value) {
    std::string result = "\"";
    for (const char ch : value) {
        if (ch == '\\' || ch == '"') result.push_back('\\');
        if (ch == '\n') {
            result += "\\n";
        } else if (ch == '\r') {
            result += "\\r";
        } else {
            result.push_back(ch);
        }
    }
    result.push_back('"');
    return result;
}

inline void print_result(const BenchArgs& args, const std::string& client,
                         const std::string& gpu_name, const std::string& renderer,
                         const std::string& window_backend,
                         const std::string& present_observed, std::uint64_t startup_ns,
                         std::uint32_t warmup_frames, std::uint64_t warmup_ns,
                         const std::vector<FrameTiming>& samples,
                         const ApiScope& api_scope) {
    std::cout << "{\"schema_version\":1,\"protocol\":\"rect-grid-v1\",\"client\":\""
              << client << "\",\"path\":\"" << args.path << "\",\"n\":" << args.n
              << ",\"gpu_name\":" << json_string(gpu_name)
              << ",\"renderer\":" << json_string(renderer)
              << ",\"window_backend\":" << json_string(window_backend)
              << ",\"framebuffer\":[1280,720],\"present_requested\":\"vsync-1\""
              << ",\"present_observed\":" << json_string(present_observed)
              << (args.capture.empty() ? "" : ",\"image_path\":" + json_string(args.capture))
              << ",\"startup_ns\":"
              << startup_ns << ",\"warmup_frames\":" << warmup_frames
              << ",\"warmup_ns\":" << warmup_ns << ",\"sample_count\":" << samples.size()
              << ",\"samples_ns\":[";
    for (std::size_t i = 0; i < samples.size(); ++i) {
        if (i != 0) std::cout << ',';
        std::cout << samples[i].loop_ns;
    }
    std::cout << "],\"api_timing_ns\":{";
    const std::array<std::pair<const char*, std::uint64_t FrameTiming::*>, 5> fields{{
        {"events", &FrameTiming::events_ns}, {"clear", &FrameTiming::clear_ns},
        {"begin", &FrameTiming::begin_ns},
        {"draw", &FrameTiming::draw_ns}, {"terminal", &FrameTiming::terminal_ns}}};
    for (std::size_t field = 0; field < fields.size(); ++field) {
        if (field != 0) std::cout << ',';
        std::cout << json_string(fields[field].first) << ":[";
        for (std::size_t i = 0; i < samples.size(); ++i) {
            if (i != 0) std::cout << ',';
            std::cout << samples[i].*(fields[field].second);
        }
        std::cout << ']';
    }
    std::cout << "},\"api_scope\":{";
    std::cout << "\"events\":" << json_string(api_scope.events) << ','
              << "\"begin\":" << json_string(api_scope.begin) << ','
              << "\"clear\":" << json_string(api_scope.clear) << ','
              << "\"draw\":" << json_string(api_scope.draw) << ','
              << "\"terminal\":" << json_string(api_scope.terminal) << "}}\n";
}

template<class F>
inline bool warm_up(F&& frame, std::uint32_t& frames, std::uint64_t& elapsed_ns) {
    const auto begin = std::chrono::steady_clock::now();
    do {
        if (!frame()) return false;
        ++frames;
        elapsed_ns = static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
            std::chrono::steady_clock::now() - begin).count());
    } while (frames < 120 || elapsed_ns < 3'000'000'000ULL);
    return true;
}

template<class F>
inline bool collect_samples(F&& frame, std::vector<FrameTiming>& samples) {
    samples.reserve(600);
    for (int i = 0; i < 600; ++i) {
        FrameTiming sample;
        const auto begin = monotonic_ns();
        if (!frame(sample)) return false;
        sample.loop_ns = monotonic_ns() - begin;
        samples.push_back(sample);
    }
    return true;
}

inline float rect_x(std::size_t i) { return 16.0F + 10.0F * static_cast<float>(i % 64); }
inline float rect_y(std::size_t i) { return 16.0F + 10.0F * static_cast<float>(i / 64); }
