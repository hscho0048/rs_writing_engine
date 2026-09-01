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
| **Active tool** | engine | `set_tool` / `set_tool_style` (shell: `writing_engine_set_tool_style`), pushed when the user changes tools | Engine wins. `InputEvent::tool_type` is **informational** — read for haptic waveform selection and diagnostics, never to select the tool. An event naming a different tool changes nothing (`an_event_cannot_change_the_engines_tool`). |
| **Tool style** (colour, width, opacity, pressure/tilt enable, smoothing, pressure sensitivity) | engine | `set_tool_style`, rAF-debounced on change; before a pen-down the host re-sends it if the last acknowledged push does not match what the UI shows, so a stroke never starts stale | Engine wins. A stroke commits with the style the engine held at *its* pen-down. `set_tool` resets style to that tool's defaults, so a host that calls it must follow with `set_style` — `writing_engine_set_tool_style` does both atomically, which is why it is the API the host actually calls. |
| **Temporary tool** (stylus barrel button, eraser tip) | host, per event | `InputEvent::temporary_tool_type` / `temporary_tool_width` on every event of the affected stroke | Host wins, for that event only. This is genuinely per-event state — a button is held or it is not — and it is the one tool field the engine still obeys. The engine restores the canonical tool and style afterwards. |
| **Eraser mode** (partial vs whole-stroke) | host, per event | `InputEvent::eraser_mode` | Host wins. Frontend-only UI state with no engine-side counterpart; a temporary barrel-button eraser overrides it to `Stroke`. |
| **Eraser width** | engine | `set_tool_style` with `tool_type = eraser`; the temporary barrel eraser carries its own `temporary_tool_width` | Engine wins. The erase radius is `max(style.width, 12) / 2`. |
| **Palm rejection: contact size** | engine | none — a fixed 32-unit contact threshold in `TouchBlocker::looks_like_palm` | Engine wins, always. Not configurable; it is a property of what a palm is, not a preference. |
| **Palm rejection: pen-proximity window** | engine applies, host owns the value | `set_palm_rejection_ms` (shell: `writing_engine_set_palm_rejection_ms`), pushed on change | Engine wins. It sees a timestamp on every event, so it is the side that can answer "too soon after the pen lifted". The host keeps its own copy only for UI-level suppression (not starting a provisional finger stroke); if the two ever disagree, the engine's answer is the one that decides whether ink appears. |
| **Gesture mode** (two-finger pan/zoom active) | engine | `set_gesture_mode`, pushed on change | Engine wins. Routes touch to `Gesture` instead of `Palm`. |
| **Touch drawing allowed** | host, per event | `InputEvent::allow_touch_drawing` | Host wins. It depends on the host's input-source classification, which the engine cannot see. |
| **Coordinate mapping** (screen → page) | host | `InputEvent::x` / `y`, already in page coordinates, plus `scale` / `offset_x` / `offset_y` for the viewport | Host wins. Only the host knows its own layout, zoom and device pixel ratio. The native overlay mirrors the page rect for the same reason (`OverlayRoute`). |
| **Page bounds** (page size, which page is current) | engine | `WritingEngine::new` / `add_page` set the size; `set_current_page`, or `InputEvent::page_id` on any event | Engine wins. A non-empty `page_id` on an event switches the current page — cheap and unambiguous, because the host is the only thing that can know which page was touched. |
| **Ink geometry** (resampling, smoothing, taper, ribbon construction) | engine | `RenderItem::path_d` / `path_joins` / `path_fill` on every committed item | Engine wins. The host draws the path it is given and does not rebuild it. Byte-gated against the reference implementation in `tests/ink_path_parity.rs`. |
| **Ink appearance the engine cannot rasterize** (pencil graphite grain, blend mode) | engine describes, host renders | `RenderItem::blend_mode`, `RenderItem::grain_seed` | Engine wins on the *parameters*. The host chooses how to realize them (an SVG mask, a canvas pattern), but must not invent the values — it used to special-case `tool === 'pencil'` for blend and fall back to `stroke_id` for the grain seed, and both are now stated. |
| **Wet ink** (the stroke under the pen, before commit) | host | `RenderItem::is_preview`; preview items carry no `path_d` | Host wins. It renders transient geometry at frame rate against a stroke the engine has not committed. The engine still emits preview packets so the host knows what it has accepted. |
| **Undo / redo** | engine | `undo()` / `redo()`; `can_undo()` / `can_redo()` for enablement | Engine wins. The host has no shadow stack — it asks. Gestures and keyboard shortcuts are host concerns that resolve to these two calls. |
| **Save triggering** | host | `save_document_json()` when the host decides to persist | Host wins. The engine never writes to disk and has no timer; it reports a bumped `RenderPacket::revision` so the host can debounce on real change. |
| **Document lifecycle** (open, close, active document) | engine (`WorkspaceEngine`) | `open_document` / `close_document` / `set_active_document` | Engine wins. One workspace holds every open document; the host addresses them by `document_id`. |
| **Audio session** | host, per event | `InputEvent::audio_session_id` / `audio_time_ms`, copied onto the stroke | Host wins. Only the host knows when a recording started. |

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
