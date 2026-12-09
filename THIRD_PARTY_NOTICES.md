# Third Party Notices

This project currently uses only Rust crates declared in `Cargo.toml`.

| Dependency | Purpose | License policy |
|---|---|---|
| flate2 | Flate (de)compression for PDF streams | MIT OR Apache-2.0 |
| serde | Serialization derives and traits | MIT OR Apache-2.0 |
| serde_json | JSON save/load | MIT OR Apache-2.0 |
| bincode | Binary transport for RenderPacket across the FFI | MIT |
| tiny-skia | Optional (`reference-renderer` feature): CPU reference rasterizer | BSD-3-Clause; test/tooling only |
| jni | Optional (`android-jni` feature): JNI boundary | MIT OR Apache-2.0; check before an Android release |
| wasm-bindgen | Optional WASM/TypeScript binding generation behind the `wasm` feature | MIT OR Apache-2.0; check with `cargo-about` / `cargo-deny` before WASM release |

Before commercial distribution, generate a complete notice file using a license scanner such as `cargo-about` and verify the result with legal review.

No third-party PDF writer, OCR model, font, icon, image, or template asset was added for the search/PDF implementation.
