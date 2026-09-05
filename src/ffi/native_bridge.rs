mod engine_api;
mod support;
mod workspace_api;

// The reference renderer's one export. Gated with the renderer itself, so the
// default (Tauri) build's symbol table is unchanged.
#[cfg(feature = "reference-renderer")]
mod render_api;

pub use engine_api::*;
#[cfg(feature = "reference-renderer")]
pub use render_api::*;
pub use support::FfiBytes;
pub use workspace_api::*;

#[cfg(test)]
mod tests;
