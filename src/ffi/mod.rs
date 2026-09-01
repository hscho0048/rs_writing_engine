pub mod native_bridge;

#[derive(serde::Deserialize)]
struct OpenDocumentRequest {
    document_id: String,
    title: String,
    width: f32,
    height: f32,
}
