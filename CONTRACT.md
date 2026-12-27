# Host / engine contract

`writing_engine` is a headless writing engine. It owns documents, ink geometry
and ink appearance; the host owns the screen, the settings UI, and the operating
system. This file is the boundary between them: for every piece of state, who
decides it, when it crosses, and what happens when the two disagree.

Read it before changing an engine API or a host call site. "The other side
handles it" is the failure mode this document exists to prevent.

## The one rule

**State the engine owns is pushed to it on change, never re-derived per event.**

An `InputEvent` describes a physical event: where the pointer is, how hard, when.
It is not a place to restate configuration. Before v2-3 it was: every event
carried `tool_type`, the engine synced from it, and because `set_tool` resets the
style to that tool's defaults, the sync silently discarded whatever style the
host had just pushed. The host worked around that by re-sending the style before
every stroke. Both halves of that are gone.

## Ownership table

| State | Owner | Sync point | On disagreement |
|---|---|---|---|
| **Active tool** | engine | `set_tool`, pushed when the user changes tools (InkDesk's shell pushes it through its own `writing_engine_set_tool_style` Tauri command; C ABI: `writing_workspace_set_tool_style_json`; see "Naming" below) | Engine wins. `InputEvent::tool_type` is **informational** — read for haptic waveform selection and diagnostics, never to select the tool. An event naming a different tool changes nothing (`an_event_cannot_change_the_engines_tool`). A push that lands *during* a stroke takes effect on the NEXT stroke; see "a stroke owns its tool" below. |
| **Tool style** (colour, width, opacity, pressure/tilt enable, smoothing, pressure sensitivity) | engine | `set_style`, rAF-debounced on change; before a pen-down the host re-sends it if the last acknowledged push does not match what the UI shows, so a stroke never starts stale | Engine wins. A stroke commits with the style the engine held at *its* pen-down. `set_tool` resets style to that tool's defaults, so a host that calls it must follow with `set_style`. |
| **Temporary tool** (stylus barrel button, eraser tip) | host, per event | `InputEvent::temporary_tool_type` / `temporary_tool_width` on every event of the affected stroke | Host wins, for that event only. This is genuinely per-event state — a button is held or it is not — and it is the one tool field the engine still obeys. The engine restores the canonical tool and style afterwards. |
| **Eraser mode** (partial vs whole-stroke) | host, per event | `InputEvent::eraser_mode` | Host wins, always — the engine reads the field and never writes it. When a barrel-button eraser should also mean whole-stroke, it is the HOST that sets `eraser_mode: stroke` alongside `temporary_tool_type` (both of InkDesk's paths do: `apply_temporary_mapping`, `stylusButtonMapping`). Read for the whole stroke off the pen-down event, like the tool. |
| **Eraser width** | engine | `set_style` after `set_tool(Eraser)`; the temporary barrel eraser carries its own `temporary_tool_width` | Engine wins. The erase radius is `max(style.width, 12) / 2`. |
| **Palm rejection: contact size** | engine | none — a fixed 32-unit contact threshold in `TouchBlocker::looks_like_palm` | Engine wins, always. Not configurable; it is a property of what a palm is, not a preference. |
| **Palm rejection: pen-proximity window** | engine applies, host owns the value | `set_palm_rejection_ms` (shell: `writing_engine_set_palm_rejection_ms`), pushed on change | Engine wins. It sees a timestamp on every event, so it is the side that can answer "too soon after the pen lifted". The host keeps its own copy only for UI-level suppression (not starting a provisional finger stroke); if the two ever disagree, the engine's answer is the one that decides whether ink appears. |
| **Touch drawing allowed** | host, per event | `InputEvent::allow_touch_drawing` | Host wins. It depends on the host's input-source classification, which the engine cannot see. |
| **Coordinate mapping** (screen → page) | host | `InputEvent::x` / `y`, plus `scale` / `offset_x` / `offset_y` | Host wins. Only the host knows its own layout, zoom and device pixel ratio. The native overlay mirrors the page rect for the same reason (`OverlayRoute`). The engine applies `(xy - offset) / scale` to every event, so a host that has already mapped to page space sends the identity viewport (`scale: 1`, zero offsets) — which is what both of InkDesk's input paths do. Coordinates are clamped to ±`geometry::MAX_COORDINATE` on the way in; see "the one rule about floats" below. |
| **Page bounds** (page size, which page is current) | engine | `WritingEngine::new` / `add_page` set the size; `set_current_page`, or `InputEvent::page_id` on any event | Engine wins. A non-empty `page_id` on an event switches the current page — cheap and unambiguous, because the host is the only thing that can know which page was touched. |
| **Ink geometry** (resampling, smoothing, width limiting, ribbon construction) | engine | `RenderItem::path_d` / `path_joins` / `path_fill` on every committed item, for **every** ink tool | Engine wins. The host draws the path it is given and does not rebuild it. Byte-gated against the reference implementation in `tests/ink_path_parity.rs`. |
| **Ink appearance the engine cannot rasterize** (pencil graphite grain, blend mode) | engine describes, host renders | `RenderItem::blend_mode`, `RenderItem::grain_seed`, over the footprint `path_d` gives (see "Every ink tool ships a path") | Engine wins on the *parameters*. The host chooses how to realize them (InkDesk rubs it out of the points, `render-pencil.js`), but must not invent the values — it used to special-case `tool === 'pencil'` for blend and fall back to `stroke_id` for the grain seed, and both are now stated. |
| **Appearance realisation** (what the geometry and the parameters above actually look like as pixels) | engine | `render::reference::render_page` (feature `reference-renderer`), and the golden images in `tests/fixtures/reference_png/` | Reference renderer defines it; hosts match it within the stated tolerance. It is a rasterizer of record, not a display path — a host draws from `RenderItem` and never asks the engine for pixels. Two exceptions it does **not** define, and does not pretend to: text items (they need a font) and the pencil's graphite grain (worked out by the host from the points; the PDF writer has its own copy, `pdf/pencil.rs`). `frontend/tests/reference-render-parity.cjs` states the tolerance and measures it: no pixel fully covered on both sides may differ, the inked bounding box may not move by more than 1px, and coverage may not differ by more than 5%. Antialiasing fringe is where a host is allowed to disagree, and only there. |
| **Wet ink** (the stroke under the pen, before commit) | host | `RenderItem::is_preview`; preview items carry no `path_d` | Host wins. It renders transient geometry at frame rate against a stroke the engine has not committed. The engine still emits preview packets so the host knows what it has accepted. A pointer cancel/leave DISCARDS the wet stroke and names it in `RenderPacket::discarded_stroke_ids` so the host can un-draw it. A partial erase's pen-up also uses it for strokes to drop and append again (they are in `render_items`), to restore their drawing order. So does a pointer down while a stroke is still in flight: the new stroke supersedes it (see "A stroke owns its tool"). |
| **Undo / redo** | engine | `undo()` / `redo()`; `can_undo()` / `can_redo()` for enablement | Engine wins. The host has no shadow stack — it asks. Gestures and keyboard shortcuts are host concerns that resolve to these two calls. While a stroke is in flight, `undo()` discards it (`discarded_stroke_ids`) and leaves history alone. |
| **Save triggering** | host | `save_document_json()` when the host decides to persist | Host wins. The engine never writes to disk and has no timer; it reports a bumped `RenderPacket::revision` so the host can debounce on real change. |
| **Document lifecycle** (open, close, active document) | engine (`WorkspaceEngine`) | `open_document` / `close_document` / `set_active_document` | Engine wins. One workspace holds every open document; the host addresses them by `document_id`. |
| **Audio session** | host, per event | `InputEvent::audio_session_id` / `audio_time_ms`, copied onto the stroke | Host wins. Only the host knows when a recording started. |

## Naming: `set_tool_style` is not an engine API

The table above says `set_tool` and `set_style` because those are the two methods
`WritingEngine` has. `writing_engine_set_tool_style` is InkDesk's own Tauri
command, which calls both in one lock so a tool change and the style it needs
cannot interleave — the reason it exists, and the reason the shell never calls
`set_tool` alone. It is not an engine method and **not** a C ABI export.

The C ABI spells the same idea a third way. `writing_workspace_set_tool_style_json`
takes `{"tool": ToolType, "style": StrokeStyle, "palm_rejection_ms"?: u32}` and
calls `set_tool` then `set_style` against one borrow, for the same reason the
Tauri command does: `set_tool` resets the style to that tool's defaults, so the
two cannot be separated without a window in which the engine holds a style
nobody asked for. It exists because until it did, an embedder reaching the engine
only through that ABI drew with the pen defaults forever — `InputEvent::tool_type`
is informational (first row of the table), so there was nothing else to say.

It is on the workspace half only. That is the half an embedder drives anyway, and
the same `WorkspaceEngine*` also feeds `writing_engine_render_page_rgba`, so one
handle covers open, set tool, draw, render and self-check. There is deliberately
no `writing_engine_set_tool_style_json` for the single-document half: that
surface is the one to shrink.

## The path grammar is M/L/Q/Z/A, absolute, and `A` is always a circle

`path_d` and `path_joins` are SVG path data, but only a five-command subset of
it, and a host that parses them should reject the rest rather than guess:

| command | args | producer | shape |
|---|---|---|---|
| `M` | 2 | every builder | subpath start |
| `L` | 2 | `points_to_path` tail, ribbon quad corners | line |
| `Q` | 4 | `points_to_path` midpoint curve | quadratic |
| `Z` | 0 | every ribbon quad, every disc | close |
| `A` | 7 | join and cap discs | circular half-arc |

Every command is **absolute** — there are no relative (lowercase) forms — and
numbers are formatted like JavaScript's `Number#toString`, so they can carry an
exponent (`1e-5`): a parser must not mistake that `e` for a command. `A` is
always a **circle**: `rx == ry` and the x-axis rotation is always 0, because the
only producer is a join disc. An elliptical or rotated arc is a bug in the
engine, not an input to handle.

Hosts on a platform with a real SVG path parser (WPF `Geometry.Parse`, Canvas2D
`Path2D`, Android `PathParser`) can hand the string straight over — note that
the ribbons need **nonzero** winding, which several of those default away from.
Hosts without one port `src/render/reference/path.rs`, which is this grammar and
nothing wider: it panics on any other command, on a wrong argument count, and on
an `A` that is not circular and unrotated. `canvases/python-qt` is a port of it.

## Every ink tool ships a path

`RenderItem::path_d` is not optional per tool: every tool that puts ink on the
page ships one, and the host draws it. There is no tool whose geometry the host
is expected to derive for itself — deriving it is the thing the "Ink geometry"
row exists to prevent, and a tool that shipped nothing would force exactly that.

**Pencil ships its footprint.** Its *appearance* is grain, and that stays
host-owned — but where the graphite sits is geometry, so the engine says it in
`path_d` / `path_joins`. A host without grain fills that at `RenderItem::opacity`.
InkDesk works the grain out per pixel from `render_points` (pressure, tilt, width),
`blend_mode` and `grain_seed`; for that the pencil's points carry the pressure the
Pressure setting leaves of the pen's: 1 with the setting off.

`path_d` is the exact outline of what the reference renderer fills. InkDesk's grain
thins out past it, to 1.35 half widths (`EDGE_END`), so do not clip the pencil to it.
The footprint and the reference renderer's outer layer come out of the same
`ribbon_paths_from(&samples, &half_widths)` call, so they are the same two
strings. The gate is in `render::reference`
(`pencil_is_a_feather_stack_over_the_footprint_the_engine_ships`): filling the
shipped path alone covers the feather stack's pixels to within 1%, and the forty
golden PNGs do not move, because the reference still builds its stack from
`render_points` rather than from the path.

The rule this replaces was that pencil shipped no path and a host rebuilt the
footprint from `render_points`. That could not be made to work: the ribbon is
arc-length resampled and width-limited at its ends *after* those points, so a rebuild
overshot the ink by six page units at the end of the shared pencil fixture, with
nothing in the packet reporting it. A Rust host could call
`variable_width_ribbon` and match; a host on the C ABI had no way at all.

## A stroke owns its tool

The ownership table says when state crosses. This says when it *takes effect*.

A stroke's tool, style and eraser mode are decided at pointer down and hold
until pointer up, cancel or leave. Nothing re-routes a stroke already in flight:
not a `set_tool` / `set_style` push, not `temporary_tool_type` appearing or
disappearing on a later event of the same stroke.

That is not a restriction on the host — it may push whenever it likes, and the
push is not dropped, it lands on the next stroke. It is a consequence of what a
stroke is: the builder accumulating points belongs to the tool that created it,
so an event answered by a different handler either feeds the wrong structure or
abandons the right one. Both were reachable in practice. A barrel button pressed
mid-stroke erased the ink under the tip and dropped that sample from the stroke,
because the hosts resend `temporary_tool_type` on every event of the affected
stroke rather than only the first. A toolbar tap with the other hand while the
pen rested on the page did worse: to the eraser it erased and the wet stroke was
never committed nor cleared, to the lasso it consumed the stroke's own points as
a selection path and reported the stroke as deleted.

The temporary stylus remap therefore still decides the tool — at pen-down, like
every other tool source. Holding the button and then drawing over ink still
erases; that is what the button is for.

A stroke also owns its **pointer**. Only the `pointer_id` that put it down can
move or end it: a move, up, cancel or leave from any other pointer gets an empty
packet and leaves the stroke alone. The engine used to apply those events to
whatever stroke was in flight, so the browser's pen-takeover `pointer_cancel`
discarded the native overlay's stroke and the overlay's own pen-up then got an
empty packet. Its ink was lost and the host never saw the stroke end.

A pointer **down** always starts a new stroke, whoever is in flight. A stroke
still in flight is discarded and named in `discarded_stroke_ids` on the down's
packet, alongside the new stroke's preview. This holds for the same pointer too
(its terminal event was lost). The engine does not refuse the down, because the
overlay takes a stroke over from the browser exactly this way, and a refused down
would wedge input for good once an owner's terminal event goes missing.

## The one rule about floats

Coordinates, pressures, widths and viewport factors arrive as host floats over
IPC, and `serde_json` parses an out-of-range literal (`1e39`) into
`f32::INFINITY` rather than failing. **The engine clamps them at its boundary**
(`geometry::clamp_coordinate` and friends, `WritingEngine::to_page_point`,
`StrokePoint::from_event`, `set_style`) and clamps the results of its own
transforms, so no non-finite value reaches geometry.

This is not defensive tidiness. The ink path resampler walks a segment in fixed
steps, and an infinite segment end is one those steps never reach; the page
spatial index enumerates grid cells, and cell counts grow with the area of a
bounding box. Both turn a bad float into an unbounded loop, and the host runs
every engine call under a single mutex — including the one its close path takes.
A clamped coordinate draws a wrong-looking stroke the user can undo. An
unclamped one hangs the application.

## What an InputEvent is for

Everything on `InputEvent` is one of:

* **physical** — position, pressure, tilt, timestamp, pointer id and type, contact
  size, buttons;
* **per-event by nature** — the temporary stylus-button remap, eraser mode,
  whether touch drawing is allowed, the audio session;
* **informational** — `tool_type`, which the haptics layer reads to pick a
  waveform and diagnostics read to explain a stroke.

If a new field would be the same on every event of a session, it belongs in a
push, not on the event.

## Embedding notes

* The FFI surface is `ffi::native_bridge`. It is the real embedding path and has
  its own tests; there is no wasm or flutter bridge.
* `RenderPacket::to_bytes` is bincode, which is **not** self-describing: a field
  added to `RenderItem` shifts every byte after it, so a hand-written decoder on
  the host side must be updated in the same change. Regenerate the reference
  bytes with `cargo test --lib emit_bincode_fixture -- --ignored --nocapture`.
* Timestamps are host-supplied milliseconds. The engine never reads a clock, so a
  host that replays events replays them exactly — including the palm window.
