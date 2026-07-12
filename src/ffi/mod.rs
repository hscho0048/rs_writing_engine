pub mod flutter_bridge;
pub mod native_bridge;
pub mod wasm_bridge;

#[derive(serde::Deserialize)]
struct OpenDocumentRequest {
    document_id: String,
    title: String,
    width: f32,
    height: f32,
}
