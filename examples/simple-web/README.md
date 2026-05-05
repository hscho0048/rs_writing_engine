# Simple Web Demo

Minimal static frontend for the WASM bridge.

## Build the WASM package

Run this from the repository root:

```powershell
cargo install wasm-pack
wasm-pack build --target web --features wasm
```

This generates `pkg/writing_engine.js`, which the demo imports from `../../pkg/writing_engine.js`.

## Open the demo

Run a static file server from the repository root:

```powershell
python -m http.server 8088
```

Then open:

```text
http://localhost:8088/examples/simple-web/
```

The demo sends pointer events to `WasmWritingEngine`, renders `RenderPacket` values on a canvas, applies caller-provided OCR text to the search index, and exports PDF bytes from the engine.

Use `Run all tool test` to exercise every exposed tool in one pass:

- Pen
- Pencil
- Marker
- Highlighter
- Brush
- Eraser
- Lasso
- Shape
- Text

The log panel reports render, selection, deletion, search, and PDF byte results.

The canvas renderer reads `render_points` first, so stylus pressure and tilt values can affect segment width in the demo. Mouse input uses browser fallback pressure values, so real pressure testing requires a stylus device and browser support for `PointerEvent.pressure`, `tiltX`, and `tiltY`.
