use serde::{Deserialize, Serialize};

use crate::geometry::clamp_ratio;
use crate::input::input_event::InputEvent;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub timestamp: u64,
    pub speed: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub azimuth: f32,
    pub altitude: f32,
    pub twist: f32,
}

impl StrokePoint {
    pub fn new(x: f32, y: f32, timestamp: u64) -> Self {
        Self {
            x,
            y,
            pressure: 1.0,
            timestamp,
            speed: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            azimuth: 0.0,
            altitude: 0.0,
            twist: 0.0,
        }
    }

    /// Build a point from an event's stylus payload. `page_x`/`page_y` are
    /// already clamped by `WritingEngine::to_page_point`; every remaining field
    /// is clamped here, because all of them cross the IPC boundary as host
    /// floats and a `NaN` pressure would propagate straight into the per-point
    /// width and out into the ink path.
    pub fn from_event(event: &InputEvent, page_x: f32, page_y: f32) -> Self {
        let angle = |value: Option<f32>| clamp_ratio(value.unwrap_or(0.0), -360.0, 360.0, 0.0);
        Self {
            x: page_x,
            y: page_y,
            pressure: clamp_ratio(event.pressure.unwrap_or(1.0), 0.0, 1.0, 1.0),
            timestamp: event.timestamp,
            speed: 0.0,
            tilt_x: angle(event.tilt_x),
            tilt_y: angle(event.tilt_y),
            azimuth: angle(event.azimuth),
            altitude: angle(event.altitude),
            twist: angle(event.twist),
        }
    }
}
