//! The web embedding path (feature `wasm`), a mirror of the C ABI's workspace
//! surface.
//!
//! Same five calls, same JSON in and out, same ownership story minus the frees —
//! JS strings are garbage collected, so there is no `free_string` here and
//! nothing else differs. A web host and a native host therefore read the same
//! half of [`CONTRACT.md`], and a bug found through one is a bug in the other.
//!
//! It exists because `canvases/web-ts` is a real web host that asked for it. The
//! previous wasm bridge was deleted for the opposite reason: nothing used it, so
//! every field added to a packet had to be carried through a surface with no
//! consumer. This one is the size that host needs and grows when another does.
//!
//! Deliberately NOT here, because the C ABI's reasons apply unchanged:
//!
//! * the single-document `writing_engine_*` half — a host holding one document
//!   should hold it in a workspace, which is also what the renderer takes;
//! * `writing_engine_render_page_rgba` — that is a verification entry point for
//!   a canvas checking itself, and a browser checks itself against the same
//!   oracle binary every other canvas uses, out of process;
//! * PDF export, OCR and search, none of which a canvas does.

use wasm_bindgen::prelude::wasm_bindgen;

use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::input::input_event::InputEvent;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;

/// A workspace, held by JS as an opaque object rather than a pointer.
///
/// The C ABI's `writing_workspace_create` / `_free` pair becomes a constructor
/// and the JS garbage collector; `wasm_bindgen` emits a `free()` for a host that
/// wants to drop it early.
#[wasm_bindgen]
pub struct Workspace {
    inner: WorkspaceEngine,
}

/// The same `{"tool", "style"?, "palm_rejection_ms"?}` body the C ABI takes.
#[derive(serde::Deserialize)]
struct ToolStyleRequest {
    tool: ToolType,
    #[serde(default)]
    style: Option<StrokeStyle>,
    #[serde(default)]
    palm_rejection_ms: Option<u32>,
}

/// `{"error": "…"}`, the shape every string-returning C export answers with.
fn error(message: impl std::fmt::Display) -> String {
    serde_json::json!({ "error": message.to_string() }).to_string()
}

fn ok() -> String {
    r#"{"ok":true}"#.to_string()
}

#[wasm_bindgen]
impl Workspace {
    /// `writing_workspace_create`.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Workspace {
        Workspace {
            inner: WorkspaceEngine::new(),
        }
    }

    /// `writing_workspace_open_new_document`. The new document has one page,
    /// `page_001`, at `width` x `height`.
    #[wasm_bindgen(js_name = openNewDocument)]
    pub fn open_new_document(
        &mut self,
        document_id: &str,
        title: &str,
        width: f32,
        height: f32,
    ) -> String {
        match self.inner.open_new_document(document_id, title, width, height) {
            Ok(()) => ok(),
            Err(problem) => error(problem),
        }
    }

    /// `writing_workspace_set_tool_style_json`. `style` is optional and absent
    /// means that tool's engine defaults — see CONTRACT.md, "Active tool".
    #[wasm_bindgen(js_name = setToolStyleJson)]
    pub fn set_tool_style_json(&mut self, document_id: &str, json: &str) -> String {
        let request = match serde_json::from_str::<ToolStyleRequest>(json) {
            Ok(request) => request,
            Err(problem) => return error(problem),
        };
        let Some(engine) = self.inner.engine_mut(document_id) else {
            return error(format_args!("document not found: {document_id}"));
        };
        engine.set_tool(request.tool);
        if let Some(style) = request.style {
            engine.set_style(style);
        }
        if let Some(milliseconds) = request.palm_rejection_ms {
            engine.set_palm_rejection_ms(milliseconds);
        }
        ok()
    }

    /// `writing_workspace_handle_pointer_event_json`: one `InputEvent` in, one
    /// `RenderPacket` out, routed by the event's own `document_id`.
    #[wasm_bindgen(js_name = handlePointerEventJson)]
    pub fn handle_pointer_event_json(&mut self, input_json: &str) -> String {
        serde_json::from_str::<InputEvent>(input_json)
            .map_err(|problem| problem.to_string())
            .and_then(|event| {
                self.inner
                    .handle_pointer_event(event)
                    .map_err(|problem| problem.to_string())
            })
            .and_then(|packet| serde_json::to_string(&packet).map_err(|problem| problem.to_string()))
            .unwrap_or_else(error)
    }

    /// `writing_workspace_render_pages_json`: a `PageViewRequest` array in, a
    /// `PageRenderResult` array out.
    #[wasm_bindgen(js_name = renderPagesJson)]
    pub fn render_pages_json(&mut self, requests_json: &str) -> String {
        serde_json::from_str::<Vec<PageViewRequest>>(requests_json)
            .map_err(|problem| problem.to_string())
            .and_then(|requests| {
                self.inner
                    .render_pages(&requests)
                    .map_err(|problem| problem.to_string())
            })
            .and_then(|results| {
                serde_json::to_string(&results).map_err(|problem| problem.to_string())
            })
            .unwrap_or_else(error)
    }
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}
