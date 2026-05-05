use serde::{Deserialize, Serialize};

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

    pub fn from_event(event: &InputEvent, page_x: f32, page_y: f32) -> Self {
        Self {
            x: page_x,
            y: page_y,
            pressure: event.pressure.unwrap_or(1.0).clamp(0.0, 1.0),
            timestamp: event.timestamp,
            speed: 0.0,
            tilt_x: event.tilt_x.unwrap_or(0.0),
            tilt_y: event.tilt_y.unwrap_or(0.0),
            azimuth: event.azimuth.unwrap_or(0.0),
            altitude: event.altitude.unwrap_or(0.0),
            twist: event.twist.unwrap_or(0.0),
        }
    }
}
