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
smoothing, a low-pass over the per-point widths, end tapering, and a union of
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
