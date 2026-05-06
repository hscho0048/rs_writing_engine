# Writing Engine

Frontend-independent Rust writing engine skeleton for a Flutter-first handwriting app.

This project is generated from the final Rust writing engine requirements document. The crate keeps UI-specific logic out of the core engine and returns render data rather than drawing directly.

## Included MVP Scope

- Pen, pencil, marker, brush, and highlighter stroke creation
- Page-coordinate storage with viewport-based coordinate mapping
- Strict touch blocking outside gesture mode
- Platform-neutral palm rejection and stylus button input fields
- Whole-stroke eraser hit testing
- Incremental render packets and dirty regions
- GPU/Skia-friendly render points with per-point pressure, width, speed, tilt, azimuth, altitude, and twist
- Page/document storage models
- Workspace session layer for multiple open documents and multi-page render requests
- JSON save/load
- Undo/redo command stack for add/delete/replace stroke
- Partial eraser support that replaces an erased stroke with remaining stroke fragments
- PDF annotation data models and dependency-free PDF export
- OCR-result-backed handwriting search index
- JSON, Dart FFI/C ABI, WASM, and native frontend adapter boundaries
- License/dependency policy placeholders

## Build

```bash
cargo check
cargo test
```

## Frontend Integration

The core engine stays UI-independent. Frontends send JSON `InputEvent` values and receive JSON `RenderPacket` values or PDF bytes.

- Flutter/Dart FFI and native clients can use the exported C ABI symbols in `src/ffi/native_bridge.rs`.
- Web clients can build with `--features wasm` to expose the `WasmWritingEngine` wrapper through `wasm-bindgen`.
- Simple Flutter or server-side Rust adapters can use the safe JSON helpers in `src/ffi/flutter_bridge.rs`.
- Multi-document apps can use `WorkspaceEngine` or `WasmWorkspaceEngine` to route events by document and render multiple pages for split views.
- Platform adapters can leave unsupported stylus fields as `null` or default values. The engine accepts normalized `stylus_button`, `is_eraser_tip`, raw `buttons`, and touch contact size fields without depending on a specific frontend.

Example WASM build:

```bash
cargo install wasm-pack
wasm-pack build --target web --features wasm
```

A minimal browser demo is available in `examples/simple-web`. After building the WASM package, serve the repository root and open `http://localhost:8088/examples/simple-web/`. The demo includes a `Run all tool test` button that exercises Pen, Pencil, Marker, Highlighter, Brush, Eraser, Lasso, Shape, Text, search, and PDF export.

## Minimal Usage

```rust
use writing_engine::{InputEvent, InputEventType, PointerType, ToolType, WritingEngine};

let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
engine.set_tool(ToolType::Pen);

let event = InputEvent::new(
    InputEventType::PointerDown,
    "document_001",
    "page_001",
    1,
    PointerType::Pen,
    120.0,
    300.0,
    1000,
);

let render_packet = engine.handle_pointer_event(event);
```

## Search and PDF

Search is implemented as an OCR-result-backed index. The engine does not bundle or call an OCR model; a frontend or service supplies `OcrResult` data, and the engine stores searchable text, confidence, result bounding boxes, and related stroke IDs.

PDF export is implemented without an additional PDF crate. It writes a new PDF containing page-sized writing layers, annotation objects, and optional invisible OCR text for PDF search. It does not decrypt, modify, or extract text from a source PDF.

## Service-Ready Engine Direction

The core engine now exposes renderer-neutral data that can feed Canvas 2D, WebGL/WebGPU, Flutter/Skia, or native renderers. `RenderItem.points` remains for compatibility, while `RenderItem.render_points` provides per-point pressure, effective width, speed, and tilt data for production renderers.

Palm rejection is handled before drawing. Touch input is treated as palm input outside gesture mode, large contact areas are rejected even in gesture mode, and touch input that overlaps an active pen is rejected. Normalized stylus eraser intent, such as a barrel button or eraser tip, temporarily routes a pen event through the eraser without permanently changing the selected tool.

The eraser no longer has to remove an entire stroke. When the eraser touches stored points, the engine deletes the original stroke, creates replacement fragments, records the operation as undoable history, and returns one render packet containing both deleted IDs and replacement render items.

Page-level APIs are available for adding pages, switching the current page, soft deleting pages, and requesting a full page render packet. This keeps frontend navigation separate from stroke rendering.

`WorkspaceEngine` sits above `WritingEngine` for app-level scenarios. It can open several documents, route pointer input by `document_id`, render several pages for split/two-page views, search across open documents, export one document to PDF, and expose document metadata for tabs or window lists. The frontend still owns layout, tabs, scrolling, and split-view UI.

Remaining production work before a commercial release should focus on persistent storage backends, encrypted/local document storage policy, full PDF background merging, OCR-provider integration, renderer-specific benchmarks, and device QA across Apple Pencil, S Pen, Surface Pen, mouse, and touch.

## Project Layout

```text
src/
  engine/      document/page/writing engine orchestration
  input/       pointer events, touch blocking, coalescing, hover state
  stroke/      stroke models, builder, smoothing, metrics
  tool/        tool types and default style helpers
  eraser/      hit testing and whole-stroke eraser engine
  selection/   lasso and selection primitives
  shape/       shape recognition placeholders
  transform/   viewport and coordinate mapping
  history/     command stack and operation log
  storage/     document/page data and JSON serialization
  render/      render items, layers, packets, dirty regions, cache
  pdf/         PDF annotation/export models
  search/      OCR/search index models
  sync/        sync operation/conflict placeholders
  ffi/         adapter placeholders
  legal/       license/dependency policy helpers
```

## Notes

The current code is a compile-ready MVP engine. Advanced functionality such as partial erasing, full shape recognition, OCR model execution, original PDF merging, and sync conflict resolution is represented by extension points and data models rather than production algorithms.
