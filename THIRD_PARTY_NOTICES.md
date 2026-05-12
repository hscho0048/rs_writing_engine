# Third Party Notices

This project currently uses only Rust crates declared in `Cargo.toml`.

| Dependency | Purpose | License policy |
|---|---|---|
| flate2 | Decode Flate-compressed PDF content streams for engine-side PDF text extraction | Check with `cargo-about` / `cargo-deny` before release |
| serde | Serialization derives and traits | Check with `cargo-about` / `cargo-deny` before release |
| serde_json | JSON save/load | Check with `cargo-about` / `cargo-deny` before release |
| wasm-bindgen | Optional WASM/TypeScript binding generation behind the `wasm` feature | MIT OR Apache-2.0; check with `cargo-about` / `cargo-deny` before WASM release |

Before commercial distribution, generate a complete notice file using a license scanner such as `cargo-about` and verify the result with legal review.

No third-party PDF writer, OCR model, font, icon, image, or template asset was added for the search/PDF implementation.
