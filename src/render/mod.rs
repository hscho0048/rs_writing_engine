pub(crate) mod color;
pub mod dirty_region;
pub mod ink_path;
mod ink_samples;
pub mod js_number;
pub mod render_item;
pub mod render_layer;
pub mod render_packet;

// The authoritative rasterizer for `RenderItem`. Feature-gated and off by
// default — the engine hands hosts geometry and appearance parameters; painting
// is a verification tool, not part of its job.
#[cfg(feature = "reference-renderer")]
pub mod reference;
