use crate::engine::workspace_engine::WorkspaceEngine;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;

pub mod native_bridge;

// The web embedding path, gated with the dependency it needs so a default build
// neither pulls wasm-bindgen nor knows it exists.
#[cfg(feature = "wasm")]
pub mod wasm_bridge;

// The Android embedding path, gated the same way.
#[cfg(feature = "android-jni")]
pub mod jni_bridge;

/// `{"error": "…"}`, the shape every string-returning export answers with.
pub(crate) fn error_json(message: impl std::fmt::Display) -> String {
    let escaped =
        serde_json::to_string(&message.to_string()).expect("serializing a string cannot fail");
    format!("{{\"error\":{escaped}}}")
}

/// The body of `writing_workspace_set_tool_style_json` (and its wasm / JNI
/// mirrors).
///
/// A whole `StrokeStyle` when one is sent, not the Tauri command's colour/width
/// plus a fistful of optional overrides: those overrides exist because Tauri
/// commands take named arguments and InkDesk's toolbar wants to nudge one field,
/// and the per-tool presets they start from (`style_for_tool`) are that shell's
/// UI policy, not the engine's. A C caller sends the style it wants.
#[derive(serde::Deserialize)]
struct ToolStyleRequest {
    tool: ToolType,
    /// Optional, and absent is the common case: it means "whatever `set_tool`
    /// alone would have given me", i.e. this tool's engine defaults. Requiring
    /// it made every embedder carry a copy of those defaults — a table it could
    /// only get right by reading engine source, and getting one wrong drew
    /// believable ink that was not the engine's (canvases/csharp-wpf shipped
    /// pen's preset as the fountain pen's and the parity check reported it as a
    /// colour and coverage drift). The engine owns the defaults; a host that has
    /// no opinion should not have to restate them.
    #[serde(default)]
    style: Option<StrokeStyle>,
    /// Optional, because it is a per-device host preference on a different
    /// schedule from the toolbar — absent means "leave it alone", not "zero it".
    #[serde(default)]
    palm_rejection_ms: Option<u32>,
}

/// Parse a `ToolStyleRequest` and apply it to `document_id`: `set_tool` then
/// `set_style`, in that order, because `set_tool` RESETS the style to that
/// tool's defaults. Answers `{"ok":true}` or `{"error": "…"}`.
pub(crate) fn set_tool_style_json(
    workspace: &mut WorkspaceEngine,
    document_id: &str,
    json: &str,
) -> String {
    let request = match serde_json::from_str::<ToolStyleRequest>(json) {
        Ok(request) => request,
        Err(error) => return error_json(error),
    };
    let Some(engine) = workspace.engine_mut(document_id) else {
        return error_json(format_args!("document not found: {document_id}"));
    };
    engine.set_tool(request.tool);
    if let Some(style) = request.style {
        engine.set_style(style);
    }
    if let Some(milliseconds) = request.palm_rejection_ms {
        engine.set_palm_rejection_ms(milliseconds);
    }
    r#"{"ok":true}"#.to_string()
}
