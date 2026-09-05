pub mod native_bridge;

// The web embedding path, gated with the dependency it needs so a default build
// neither pulls wasm-bindgen nor knows it exists.
#[cfg(feature = "wasm")]
pub mod wasm_bridge;
