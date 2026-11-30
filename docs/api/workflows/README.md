# Workflows

These pages connect public items without duplicating the complete runnable programs under `examples/`. GPU/display snippets are compile-only (`no_run`).

| Goal | Workflow | Canonical example |
|---|---|---|
| Window/input | [Context and window](create_context_and_window.md), [event loop](window_event_loop.md), [input](keyboard_and_mouse_input.md) | [`input_keyboard`](../../../examples/input/keyboard/src/main.rs), [`input_mouse`](../../../examples/input/mouse/src/main.rs) |
| Time | [Measure elapsed time](measure_elapsed_time.md) | [API time tests](../../../tests/api/tests/time.rs); no visual example required |
| 2D | [Draw in 2D](draw_2d.md), [custom shaders](configure_custom_shaders.md) | [`d2_rectangle`](../../../examples/d2/rectangle/src/main.rs) |
| Textured 2D color | [Verify textured color and alpha](verify_texture_color.md) | [`d2_textured_color`](../../../examples/d2/textured_color/src/main.rs) |
| Raw | [Pipeline](create_raw_pipeline.md), [geometry](create_raw_geometry.md), [uniforms](bind_raw_uniforms.md), [texture sampling](sample_raw_texture.md), [composition](compose_2d_and_raw.md) | [`raw`](../../../examples/raw/) |
| Failure | [Errors and shutdown](error_handling_and_shutdown.md) | Existing examples plus reference contracts |
