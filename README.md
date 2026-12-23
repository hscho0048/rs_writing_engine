# writing_engine

The engine behind InkDesk's handwriting: it owns the document, the ink geometry,
and what the ink looks like. It draws nothing itself — it returns render data —
so a host can put that data on a canvas, an SVG surface, or a native renderer
without reimplementing any of the hard parts.

## Architecture in three paragraphs

**The engine owns geometry and appearance.** A pointer event goes in; a
`RenderPacket` comes out, carrying the strokes that changed, the regions that
went dirty, and — for committed ink — the SVG path data to draw. Building that
path is the part hosts used to duplicate: arc-length resampling, Chaikin
smoothing, a low-pass over the per-point widths, end width limiting, and a union of
per-segment quads with round join discs. It lives in `render::ink_path`, and it
is gated byte-for-byte against the reference implementation
(`tests/ink_path_parity.rs`), because two implementations of "what ink looks
like" will always drift.

**The host owns the screen and the operating system.** Where the page is, how
big it is on this display, what a pointer event means in page coordinates, when
to persist, what the toolbar looks like — none of that is the engine's business,
and none of it is guessable from inside. The host also renders the wet stroke
under the pen (transient geometry at frame rate, against a stroke the engine has
not committed yet) and realizes the appearance parameters the engine cannot
rasterize into a path, such as the pencil's paper grain.

**[CONTRACT.md](CONTRACT.md) is the boundary.** It lists every piece of state —
tool, style, palm rejection, eraser mode and width, coordinate mapping, page
bounds, save triggering, undo — with its owner, the call that syncs it, and who
wins on disagreement. The one rule underneath it: state the engine owns is
pushed on change, never restated on every event. Read it before adding an engine
API or a host call site.

## Running the tests

```bash
cargo check --all-targets   # must be warning-free
cargo test
```

`tests/ink_path_parity.rs` replays a frozen corpus of reference output
(`tests/fixtures/ink_path/`) and requires byte-identical strings. If it fails,
the engine would draw different ink than the host does — fix the port rather
than loosening the comparison. The fixtures are generated once, by the host's
`scripts/gen-ink-path-fixtures.cjs`, and committed; tests never regenerate them.

## The reference renderer

`ink_path` says where the ink is. The reference renderer says what it looks
like: a rasterizer for `RenderItem` that turns a committed page into pixels, so
a host can be checked against a picture instead of against a description of one.
It is off by default — the engine's job is to hand a host geometry and appearance
parameters, not to paint — and lives behind one feature:

```bash
cargo test --features reference-renderer          # goldens under tests/fixtures/reference_png/
cargo run --features reference-renderer --example render_fixture -- fixture.json out.png
```

`render::reference::render_page(items, page_w, page_h, scale)` returns a
transparent `tiny_skia::Pixmap`; preview items are skipped. Over the C ABI the
same thing is `writing_engine_render_page_rgba(workspace, document_id, page_id,
scale, out_w, out_h)`, which returns unpremultiplied row-major RGBA8 and writes
the pixel size into `out_w` / `out_h`. Free it with `writing_engine_free_bytes`,
passing `FfiBytes { ptr, len, capacity }` with both `len` and `capacity` set to
`out_w * out_h * 4` — the allocation is shrunk to exactly that.

The example's input is one JSON object: `page_width`, `page_height`, `scale`, and
an `items` array of `RenderItem` exactly as `RenderPacket::render_items` carries
them, so a packet dumped out of `writing_workspace_render_pages_json` can be
pasted in unchanged.

Two things it deliberately does not define, because they are not the engine's to
own: text items (they need a font) and the pencil's graphite grain (the host
masks the feather stack with its own paper-scan texture). It draws the ungrained
feather stack, which is the host's own branch before that texture decodes.

Note that it builds pencil's stack from `render_points`, not from the footprint
`path_d` the engine ships for pencil — deliberately, so the two constructions
stay independent and the goldens can gate one against the other. See CONTRACT.md,
"Every ink tool ships a path".

`frontend/tests/reference-render-parity.cjs` is the other end: it bakes the same
corpus through the real app's committed-ink rasterizer in Chromium and compares.
Across all 40 cases, not one fully covered pixel differs; the residue is
antialiasing fringe, where Skia and tiny-skia are entitled to disagree.

## Cross-compiling for Android

`android-jni` (off by default) exposes the same workspace surface as
`Java_com_inkdesk_engine_WritingEngine_*` entry points, so an Android host needs
no C shim and its Gradle project needs no CMake — Gradle just packages the `.so`
from `jniLibs/`.

```bash
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
export ANDROID_NDK_HOME=$LOCALAPPDATA/Android/Sdk/ndk/<version>
cargo ndk -t arm64-v8a -t x86_64   -o ../canvases/android-kotlin/app/src/main/jniLibs   build --release --features android-jni,reference-renderer
```

`reference-renderer` is optional there and adds `renderPageRgba`, so an
instrumented test can check a canvas against the engine without leaving the
device. The resulting libraries link only `libc`, `libm` and `libdl`, all of
which Android provides, so nothing else has to be bundled.

The handle is a `jlong`: `create` hands back an address and `destroy` takes it
back, one for one, the same contract `writing_workspace_create` / `_free` have.

## Embedding

`ffi::native_bridge` is the embedding path: a C ABI over JSON, with the engine
and workspace as opaque pointers. There is no wasm or flutter bridge, and adding
one is not a goal — the surface exists to serve real embedders, and speculative
ones cost more than they are worth.

```c
WritingEngine* engine = writing_engine_create("document_001", "Notebook", 1080.0f, 1920.0f);
char* packet_json = writing_engine_handle_pointer_event_json(engine, event_json);
/* … use the packet … */
writing_engine_free_string(packet_json);
writing_engine_free(engine);
```

A host that watches the packet every pointer event returns already has the page.
`writing_workspace_render_pages_json` is for the times it does not — on open, or
when a page scrolls into view — and asks for whole pages rather than the change
to them. It takes an array of `{document_id, page_id}` and answers with an array
of `{document_id, page_id, packet}`, each `packet` being the same `RenderPacket`
a pointer event returns:

```json
[{"document_id": "document_001", "page_id": "page_001"}]
```

`event_json` is one `InputEvent`. Most of its `Option` fields carry no serde
default, so they are **required** — present with an explicit `null` where there
is no value — and a missing one is a parse error, not a `None`:

```json
{"event_type": "pointer_down", "document_id": "document_001", "page_id": "page_001",
 "pointer_id": 1, "pointer_type": "pen", "x": 120.0, "y": 300.0,
 "pressure": 0.42, "tilt_x": 9.0, "tilt_y": -4.0,
 "azimuth": null, "altitude": null, "twist": null,
 "timestamp": 1000, "tool_type": "pen",
 "scale": 1.0, "offset_x": 0.0, "offset_y": 0.0,
 "contact_width": null, "contact_height": null, "is_primary": true}
```

Everything else on `InputEvent` (`buttons`, `eraser_mode`, `temporary_tool_type`,
`allow_touch_drawing`, the audio fields, …) does default and may be omitted.
`tool_type` is informational: see CONTRACT.md, "Active tool".

`tilt_x`, `tilt_y`, `azimuth`, `altitude` and `twist` are **degrees**, clamped to
±360 on the way in (`StrokePoint::from_event`); `pressure` is 0..1. Worth saying
because the platforms disagree: a browser hands a host degrees already, and
Android hands it `AXIS_TILT` and `getOrientation()` in radians, so an Android
embedder converts and a web one does not.

Since `tool_type` cannot select the tool, the tool has to be pushed, and
`writing_workspace_set_tool_style_json(workspace, document_id, json)` is how.
**`style` is optional**, and leaving it out is the common case — it means
"whatever `set_tool` alone would give me", i.e. that tool's engine defaults:

```json
{"tool": "pencil"}
```

Send a style only to override them:

```json
{"tool": "highlighter",
 "style": {"color": "#FFF176", "width": 18.0, "opacity": 0.45,
           "blend_mode": "multiply", "is_highlighter": true,
           "pressure_enabled": false, "tilt_enabled": false,
           "smoothing_level": 0.12},
 "palm_rejection_ms": 250}
```

It answers `{"ok":true}`. With a style, `set_tool` resets to that tool's defaults
and `set_style` overwrites, both inside the one call, so `style` is what
survives; without one it is `set_tool` and nothing else, so the defaults are;
`palm_rejection_ms` is optional and absent leaves the current window alone. A
push that lands mid-stroke applies to the next stroke, which is the engine's
latch, not a special case here.

### The per-tool default styles

These are what a bare `{"tool": …}` push selects (`tool::*::default_style`).
An embedder does not need to send them — that is the point of `style` being
optional — so this table is for reading, not for copying into a host:

| tool | color | width | opacity | blend | pressure | tilt | smoothing |
|---|---|---|---|---|---|---|---|
| `pen`, `ballpoint` | `#000000` | 2.0 | 1.0 | normal | yes | no | 0.08 |
| `fountain_pen` | `#111111` | 5.0 | 1.0 | normal | yes | yes | 0.20 |
| `pencil` | `#333333` | 3.0 | 0.82 | multiply | yes | yes | 0.12 |
| `highlighter` | `#FFF176` | 18.0 | 0.45 | multiply | no | no | 0.12 |

`is_highlighter` is true only for the highlighter; `pressure_sensitivity` is 1.0
for all four. `ballpoint` shares the pen's preset — the two differ by tool, not
by style.

A host that copies them instead of omitting `style` is taking on a table it can
only get right by reading engine source, and getting one wrong is silent: the
canvas draws plausible ink that simply is not the engine's, and the parity check
reports it as a colour and coverage difference rather than as a style mismatch.
`canvases/csharp-wpf` shipped pen's preset as the fountain pen's exactly that
way. Omit `style`.

It is on the workspace half only, and that is enough: the same
`WorkspaceEngine*` is what `writing_engine_render_page_rgba` takes, so one handle
covers open, set tool, draw, render and self-check without leaving the ABI. The
single-document `writing_engine_*` calls have no equivalent and are not getting
one — that surface should shrink, not grow. One consequence to know: a document
opened with `writing_engine_create` cannot be rendered or styled, because both
take a `WorkspaceEngine*`.

Every returned string is owned by the caller and must be released with
`writing_engine_free_string`; byte buffers (PDF export) with
`writing_engine_free_bytes`. Nothing unwinds across the ABI — every entry point
catches panics — but what a failure looks like depends on the return type: a
call returning a string answers with `{"error": "…"}`, the two constructors
(`writing_engine_create`, `writing_engine_load_document_json`) return `NULL`, and
`writing_engine_export_pdf_bytes` returns an empty buffer, which it does not
distinguish from a document that produced no bytes. `writing_workspace_*` is the
same shape one level up, for a host holding several open documents.

A host that links the crate directly — as InkDesk's Tauri shell does — skips the
C ABI and calls `WorkspaceEngine` / `WritingEngine`:

```rust
use writing_engine::{InputEvent, InputEventType, PointerType, ToolType, WritingEngine};

let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
engine.set_tool(ToolType::Pen);

let packet = engine.handle_pointer_event(InputEvent::new(
    InputEventType::PointerDown,
    "document_001",
    "page_001",
    1,
    PointerType::Pen,
    120.0,
    300.0,
    1000,
));
```

`RenderPacket::to_bytes` is the transport InkDesk actually uses: bincode, which
is compact but **not** self-describing. A field added to `RenderItem` shifts
every byte after it, so a hand-written decoder on the host side has to change in
the same commit. Regenerate the reference bytes with
`cargo test --lib emit_bincode_fixture -- --ignored --nocapture`.

## What is here

```text
src/
  geometry.rs points and rectangles, shared by everything below
  engine/     workspace + writing engine orchestration
  input/      pointer events, palm rejection, pointer state
  stroke/     stroke model, builder, smoothing, metrics, style
  tool/       tool types and per-tool default styles
  eraser/     hit testing, whole-stroke and partial erasing
  selection/  lasso selection and transforms
  shape/      shape fitting for the shape tool
  transform/  viewport and coordinate mapping
  history/    undo/redo command stack
  storage/    document/page data, JSON serialization, spatial index
  render/     render items, packets, dirty regions, ink path construction
  pdf/        PDF import, text extraction, and dependency-free export
  search/     OCR-backed handwriting search index
  haptics/    platform-neutral stylus haptic cue selection
  ffi/        the C ABI embedding path
```

Search is an index over OCR results the host supplies — the engine bundles no
OCR model and calls none. PDF export writes a new document (writing layers,
annotations, optional invisible OCR text) without a PDF crate; merging over an
imported source PDF is the host's job.
