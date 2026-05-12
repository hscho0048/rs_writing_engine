# Dependency License Checklist

Allowed by default:

- MIT
- Apache-2.0
- BSD-2-Clause
- BSD-3-Clause
- ISC
- Zlib
- Unicode-3.0

Blocked unless separately reviewed:

- GPL
- AGPL
- Commercial-use-restricted licenses
- No-derivatives licenses
- Unknown/custom licenses

Recommended commands before release:

```bash
cargo install cargo-deny cargo-about cargo-audit
cargo deny check
cargo audit
cargo about generate about.hbs > THIRD_PARTY_NOTICES.md
```

Current implementation notes:

- PDF export is implemented inside this repository and does not add a PDF writer dependency.
- PDF text extraction uses `flate2` to decode Flate-compressed content streams before reading basic PDF text operators.
- OCR is an integration boundary only. The engine stores OCR results supplied by the caller and does not bundle an OCR model, font, dataset, or cloud OCR SDK.
- `wasm-bindgen` is optional behind the `wasm` feature and should be included in release notices only for WASM builds.
