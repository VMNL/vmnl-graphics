# Implementation Plan: #122 dynamic 2D transforms without rebuilding geometry

Source spec: GitHub issue VMNL/vmnl-graphics#122 (fetched 2026-11-25, body saved during session).
Baseline: branch `feature/timer` @ `356735d` (clean tree); issue audit baseline `faf1cbae` on `main`.
Target release: VMNL Graphics 0.2.0. Classification: Feature; impacts public API, GPU/Vulkan, shaders, examples, docs.

## Overview

Add `d2::Transform2D`, a validated, copyable CPU affine value, plus a stored per-`Shape`
transform and a per-draw `Draw2D` override captured by value into `RenderItem2D` at enqueue.
The managed 2D vertex path gains a 48-byte push-constant block (affine rows + viewport) so a
transform change is a per-draw push, never a geometry reupload, pipeline rebuild, or device wait.
Legacy `WindowBuilder::vertex_shader` keeps its `vec2 window_size` contract; a managed opt-in
(`vertex_shader_with_transform`) selects the new interface explicitly.

## Architecture decisions

- `Transform2D` stores a row-major 2x3 affine as `f32` (private fields); all math uses `f64`
  intermediates, and the f32 store boundary is explicit and tested. Construction is checked:
  NaN/infinity/out-of-range coefficients return `VMNLResult` errors before any state changes.
- Semantics: X right / Y down, positive degrees clockwise,
  `p -> translation + pivot + R(deg) * (scale * (p - pivot))`; `a.then(b)` = `b(a(p))`.
- `Drawable2D` gains a defaulted stored-transform accessor (identity default), so existing
  implementations and `render_item_2d` signatures stay source-compatible. `draw2d` is unchanged;
  new `draw2d_items([Draw2D; N])` resolves override > stored > identity, captured by value.
- Two managed pipeline variants selected at window creation by shader interface
  (legacy `vec2 window_size` vs managed 48-byte block); last vertex-shader setter wins.
  Effective nonidentity transform + legacy custom vertex shader = structured error before
  submission (no silent transform drop or shader substitution).
- Color-only delivery now; textured shapes/sprites (#117/#118) reuse the same stored transform
  later. No camera (#123), no scene graph, no batching changes.

## Task list (index; details in tasks/todo.md)

### Phase 1: CPU transform core (headless)
- [ ] T1: `Transform2D` math + validation + unit oracles
- [ ] T2: `d2` exports and module wiring

### Phase 2: stored transform + draw-item seam (headless)
- [ ] T3: `Shape::transform`/`set_transform`, `Drawable2D` default accessor, `RenderItem2D.transform`
- [ ] T4: `Draw2D` + `FrameRenderer::draw2d_items` + effective-transform API tests

### Checkpoint A (after T1-T4): headless suite green
- [ ] `just test-unit`, `just test-api`, `just doctest` pass; `just docs` clean

### Phase 3: Vulkan managed transform path
- [ ] T5: managed push block + managed default vertex shader + pipeline interface selection + builder opt-in + inspection
- [ ] T6: command-buffer per-item push + preflight conflict error
- [ ] T7: GPU tests (two transforms of one mesh in one submission, indexed/non-indexed, opaque/alpha, resize, raw interleave, shader opt-in/conflict)

### Checkpoint B (after T5-T7): GPU evidence
- [ ] `just test-gpu-compile`, `just test-gpu` pass; upload/pipeline instrumentation reported

### Phase 4: docs, example, release records
- [ ] T8: Rustdoc + API book (reference/workflows/matrices/SUMMARY) + `just docs-api-update` + `api_docs.py check`
- [ ] T9: example animating a pivoted shape drawn twice + examples README
- [ ] T10: architecture.md, deployment.md, CHANGELOG Unreleased; full CONTRIBUTING check order

### Checkpoint C: complete
- [ ] All applicable checks in CONTRIBUTING order run and reported; operator manual graphics validation requested (rendered change)

## Risks and mitigations

| Risk | Impact | Mitigation |
|------|--------|-----------|
| Legacy custom vertex shaders break when default pipeline changes push block | High | Keep legacy interface selectable; default stays compatible, conflict is a structured pre-submit error, both setter orders tested |
| f32/f64 boundary drift between CPU and GPU math | Med | f64 intermediates on CPU, explicit documented f32 boundary, tolerance-based tests, no bitwise GPU equality claims |
| Borrow API weakened to allow mutation between queue and submit | Med | Capture by value at enqueue; tests assert snapshot semantics at the owned-item boundary |
| Push-constant range vs device limits | Low | 48 bytes < 128-byte guaranteed minimum; still preflight at window creation |
| Scope creep into textures/sprites/camera | Med | Color-only delivery; #117/#118/#123 coordinate via the shared stored transform |

## Decisions (user, 2026-11-25)

- Branch: `feature/d2-transforms` from `main` (`9d67738`). One PR for the whole issue.
- API names: detailed proposal below, pending user confirmation before implementation.

## Proposed public names (detail)

| Item | Name | Rationale |
|------|------|-----------|
| Affine value | `d2::Transform2D` | Matches `Vertex2D`/`RenderItem2D` suffix style; issue-selected |
| Identity | `Transform2D::IDENTITY` const + `Default` | Issue contract |
| Constructors | `from_translation(Vector2f)`, `from_trs(translation, rotation_degrees, scale, pivot)`, `from_affine_rows([[f32;3];2])` | Issue sketch; all `-> VMNLResult<Self>` (checked) |
| Accessor | `affine_rows(self) -> [[f32;3];2]` | Row-major 2x3 mirror of constructor |
| Point map | `map_point(self, Vector2f) -> VMNLResult<Vector2f>` | Checked; rejects non-finite/out-of-range output |
| Inverse | `inverse(self) -> VMNLResult<Self>` | Structured error on singular/unrepresentable |
| Composition | `then(self, next) -> VMNLResult<Self>` | `a.then(b)` = `b(a(p))`, issue contract |
| Identity probe | `is_identity(self) -> bool` | Exact row comparison; used by legacy-shader preflight |
| Stored transform on drawable | `Drawable2D::transform_2d(&self) -> Transform2D` (defaulted to `IDENTITY`) | Mirrors `render_item_2d`; keeps existing impls compatible |
| Shape accessors | `Shape::transform()`, `Shape::set_transform(Transform2D)` | Issue sketch |
| Draw item | `d2::Draw2D<'g>` with `new(&'g dyn Drawable2D)`, `.with_transform(t)` (replaces stored, incl. explicit identity), `drawable()`, `requested_transform() -> Option<Transform2D>`, `effective_transform() -> Transform2D` | Override > stored > identity |
| Enqueue | `FrameRenderer::draw2d_items([Draw2D; N])` | Sits next to `draw2d`; item captured by value into `RenderItem2D` |
| Item getter | `RenderItem2D::transform(&self) -> Transform2D` | By-value snapshot inspection at the owned-item boundary |
| Shader interface | crate-root `VertexShaderInterface::{Legacy, Managed}`; `WindowBuilder::vertex_shader_with_transform(ShaderSource)`; `Window::requested_vertex_shader_interface()` / `effective_vertex_shader_interface()` | Last vertex-shader setter wins; explicit opt-in, no silent substitution |
| Push block (private) | `TransformPushConstants { row_x: [f32;4], row_y: [f32;4], viewport: [f32;4] }` | 48-byte std430 block per issue |

Derives on `Transform2D`: `Clone, Copy, Debug, PartialEq` (+ `Pod`/`Zeroable` if stored as
`[[f32;3];2]` to feed push constants); no `Eq` (f32), matching `Vector2f` conventions.
