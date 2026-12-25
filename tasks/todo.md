# Task list: #122 dynamic 2D transforms

Plan: tasks/plan.md. Spec: GitHub issue VMNL/vmnl-graphics#122.

## Phase 1: CPU transform core (headless)

## Task 1: Transform2D math + validation + unit oracles

**Description:** New `crates/vmnl_graphics/src/2d/transform.rs` with a copyable
`Transform2D` (private row-major 2x3 f32 fields), checked constructors and operations.

**Acceptance criteria:**
- [ ] `IDENTITY`/`Default`, `from_translation`, `from_trs(t, degrees, scale, pivot)`,
      `from_affine_rows`/`affine_rows` (row-major 2x3), `map_point`, `inverse`, `then`
- [ ] Oracle: p=(4,1), pivot=(2,1), scale=(2,3), +90deg, t=(10,20) -> (12,25); pivot -> (12,21)
- [ ] `a.then(b)` = b(a(p)); noncommuting order tested
- [ ] NaN/inf/out-of-range coefficients rejected via `VMNLResult` before state mutation
- [ ] Reflection (negative scale) and zero scale valid forward; singular inverse -> structured
      `VMNLError`; overflow -> error, no wrap/panic; f64 intermediates with tested f32 boundary

**Verification:** `just test-unit` (new unit tests in transform.rs); `just check-fmt`
**Dependencies:** None
**Files:** `crates/vmnl_graphics/src/2d/transform.rs`
**Scope:** S (1 file)

## Task 2: d2 exports and module wiring

**Description:** Export `Transform2D` from `d2` (`src/2d/mod.rs`); module docs.

**Acceptance criteria:**
- [ ] `vmnl_graphics::d2::Transform2D` importable; API docs tooling discovers it
      (`tools/api_docs.py check`)
- [ ] No change to existing exports

**Verification:** `just test-unit`, `just docs-api-check`
**Dependencies:** T1
**Files:** `crates/vmnl_graphics/src/2d/mod.rs`
**Scope:** XS

## Phase 2: stored transform + draw-item seam (headless)

## Task 3: Shape stored transform + RenderItem2D transform field

**Description:** `Shape` gains `transform: Transform2D` with `transform()`/`set_transform()`;
`Drawable2D` gains a defaulted stored-transform accessor (identity default);
`RenderItem2D` carries `transform` by value.

**Acceptance criteria:**
- [ ] `set_transform` replaces stored value; invalid transforms impossible by construction
      (constructors return `VMNLResult`), prior transform unchanged on failed construction
- [ ] `render_item_2d` captures stored transform by value
- [ ] Existing `Drawable2D` impls and `draw2d` callers compile unchanged

**Verification:** `just test-unit`, `just test-api`, `cargo check` on examples
**Dependencies:** T1, T2
**Files:** `src/2d/shape/mod.rs`, `src/2d/render_item.rs`
**Scope:** S

## Task 4: Draw2D item + draw2d_items + effective-transform API tests

**Description:** Public `Draw2D<'g>` holding `&'g dyn Drawable2D` + `Option<Transform2D>` override
with `with_transform`; `FrameRenderer::draw2d_items([Draw2D; N])` resolving
override (incl. explicit identity) > stored > identity, captured by value at enqueue.

**Acceptance criteria:**
- [ ] Override (40,0) over stored (10,0) maps origin to (40,0); explicit `then` composition -> (50,0)
- [ ] Two `Draw2D` draws of one shape share geometry handles with distinct transforms
- [ ] Snapshot semantics: mutation between queue and submit not possible via borrow API
- [ ] Headless API tests in `tests/api/tests/` cover the render-item/preflight seam

**Verification:** `just test-api`, `just doctest`
**Dependencies:** T3
**Files:** `src/2d/render_item.rs` (or new `draw.rs`), `src/window/api/render.rs`, `src/window/render/mod.rs`, `tests/api/tests/d2_transform.rs`
**Scope:** M

## Checkpoint A (after T1-T4)

- [ ] `just build-workspace`, `just check-fmt`, `just test-unit`, `just test-api`, `just doctest`, `just docs` pass
- [ ] Review with human before Vulkan work

## Phase 3: Vulkan managed transform path

## Task 5: managed push block + shader interface selection

**Description:** 48-byte std430 push block (`row_x` @0, `row_y` @16 as [a,b,t,0], `viewport`
@32 as [w,h,0,0]) + managed default vertex shader applying affine rows then viewport-to-NDC;
`WindowShaders` interface enum (Legacy/Managed), `WindowBuilder::vertex_shader_with_transform`
opt-in, last setter wins, requested/effective inspection on `Window`, layout preflight vs device
limits at window creation. Legacy `vertex_shader` keeps `vec2 window_size`.

**Acceptance criteria:**
- [ ] Default and both setter orders tested; SPIR-V offsets/stage masks/range verified
- [ ] Rust/SPIR-V layout check + device push-constant limit preflight at window creation
- [ ] Requested/effective interface inspectable

**Verification:** `just test-unit`, `just test-gpu-compile`
**Dependencies:** T4
**Files:** `src/window/shaders.rs`, `src/window/mod.rs`, `src/window/builder.rs`, `src/window/runtime/config.rs`, `src/window/inner/pipeline.rs`
**Scope:** M

## Task 6: per-item push in command buffer + preflight conflict error

**Description:** Record per-D2-item push of effective transform composed with pass mapping
(identity in no-camera case) + viewport extent, after pipeline bind, before draw. Effective
nonidentity transform with legacy custom vertex shader fails with actionable error before
submission. No reupload/pipeline rebuild/device wait per transform change.

**Acceptance criteria:**
- [ ] By-value transform from `RenderItem2D` used at record time
- [ ] Conflict error is structured and occurs before acquisition
- [ ] Two distinct transforms of one mesh record in one submission

**Verification:** `just test-gpu-compile`, `just test-gpu`
**Dependencies:** T5
**Files:** `src/window/render/command_buffer.rs`, `src/window/render/mod.rs`
**Scope:** M

## Task 7: GPU tests

**Description:** `tests/gpu` coverage: indexed + non-indexed, opaque + alpha, both transforms of
one mesh in one submission, resize, in-flight reuse, interleaving with raw passes, managed
custom-shader opt-in and legacy-shader conflict error; instrumentation reporting geometry
upload/rebuild counts vs command/push cost around a multi-frame animation after warm-up.

**Acceptance criteria:**
- [ ] Recorded-parameter or sampled-output proof for both transforms of one mesh
- [ ] Counts reported: geometry uploads/rebuilds (expect zero after warm-up), command/push cost separate
- [ ] Compatibility: old `draw2d`, `Vertex2D` literals, builder position/rotation/anchor, legacy custom shaders

**Verification:** `just test-gpu-compile`, `just test-gpu`
**Dependencies:** T6
**Files:** `tests/gpu/tests/frame_renderer.rs` (or new `d2_transform.rs`), fixtures
**Scope:** L (split further if it exceeds one session)

## Checkpoint B (after T5-T7)

- [ ] `just test-gpu-compile` and `just test-gpu` pass; instrumentation numbers recorded in report

## Phase 4: docs, example, release records

## Task 8: Rustdoc + API book + generated docs

**Description:** Rustdoc for every public item (units, defaults, errors, costs, threading,
platform limits); API-book reference pages for `Transform2D`/`Draw2D`, workflow updates
(`draw_2d.md`, `configure_custom_shaders.md`), matrices/appendices/SUMMARY; regenerate
`just docs-api-update`; verify `tools/api_docs.py` discovery.

**Acceptance criteria:**
- [ ] `just docs` (rustdoc -D warnings) clean; `just docs-api-check` passes
- [ ] Generated files regenerated, not hand-edited

**Verification:** `just docs`, `just docs-api-update`, `just docs-api-check`
**Dependencies:** T4 (T7 for shader-layout docs)
**Files:** `docs/api/**`, `src/**/*.rs` rustdoc
**Scope:** M

## Task 9: example

**Description:** `examples/d2/` example animating a pivoted shape and drawing two instances of
the same geometry in one frame; register in `examples/README.md`.

**Acceptance criteria:**
- [ ] Compiles and runs headless-compile; operator visual check listed as manual validation

**Verification:** `just build-workspace`, example runs under `just test-gpu` environment
**Dependencies:** T6
**Files:** `examples/d2/dynamic_transforms/**`, `examples/README.md`
**Scope:** S

## Task 10: release records + full completion checks

**Description:** Record accepted 0.2.0 addition in `docs/architecture.md` and `docs/deployment.md`
(manual release policy preserved); CHANGELOG `Unreleased` entry; run all applicable checks in
CONTRIBUTING.md order and report commands/results/blockers.

**Acceptance criteria:**
- [ ] Full check order executed; blockers reported
- [ ] Operator manual graphics validation requested (rendered change) and reported separately

**Verification:** CONTRIBUTING "Before Submission" sequence
**Dependencies:** T1-T9
**Files:** `docs/architecture.md`, `docs/deployment.md`, `CHANGELOG.md`
**Scope:** S

## Checkpoint C: complete

- [ ] All acceptance criteria met; PR description drafted on request (Validation section per operator-evidence rule)
