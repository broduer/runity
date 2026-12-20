use super::*;
use crate::math::{Color, Vec2};
use crate::render::Texture2D;

mod heights;
mod layers;

fn flat_ramp() -> TerrainData {
    let mut data = TerrainData::new(3, 3, Vec2::new(10.0, 10.0));
    // Center raised to 10: row iz=1 is [0, 10, 0], other rows 0.
    data.heights[3 + 1] = 10.0;
    data.sanitize();
    data
}
