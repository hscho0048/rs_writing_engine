//! `fixture.json` -> `fixture.png`: the reference renderer as a command.
//!
//! ```text
//! cargo run --features reference-renderer --example render_fixture -- fixture.json out.png
//! ```
//!
//! The input is one JSON object:
//!
//! ```json
//! {
//!   "page_width": 600,
//!   "page_height": 280,
//!   "scale": 2,
//!   "items": [ /* RenderItem, exactly as RenderPacket.render_items carries it */ ]
//! }
//! ```
//!
//! `items` is deserialized as `Vec<RenderItem>`, so a packet dumped straight out
//! of `writing_workspace_render_pages_json` can be pasted in unchanged. Preview
//! items are skipped, as they are everywhere else.
//!
//! This exists so an embedder can see what the engine says a page looks like
//! without writing any Rust — dump a packet, render it, open the PNG.

use std::process::ExitCode;

use serde::Deserialize;
use writing_engine::render::reference::render_page;
use writing_engine::render::render_item::RenderItem;

#[derive(Deserialize)]
struct Fixture {
    page_width: f32,
    page_height: f32,
    /// Device pixels per page unit. Defaults to 2, which is what the committed
    /// golden images in `tests/fixtures/reference_png/` are rendered at.
    #[serde(default = "default_scale")]
    scale: f32,
    items: Vec<RenderItem>,
}

fn default_scale() -> f32 {
    2.0
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: render_fixture <fixture.json> <out.png>");
        return ExitCode::FAILURE;
    };

    let fixture: Fixture = match std::fs::read_to_string(&input)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
    {
        Ok(fixture) => fixture,
        Err(error) => {
            eprintln!("{input}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let pixmap = render_page(
        &fixture.items,
        fixture.page_width,
        fixture.page_height,
        fixture.scale,
    );
    if let Err(error) = pixmap.save_png(&output) {
        eprintln!("{output}: {error}");
        return ExitCode::FAILURE;
    }
    println!(
        "{output}: {}x{} from {} item(s)",
        pixmap.width(),
        pixmap.height(),
        fixture.items.len()
    );
    ExitCode::SUCCESS
}
