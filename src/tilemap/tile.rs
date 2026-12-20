use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::math::Color;
use crate::render::Texture2D;

/// Integer cell coordinate used as the key of the tile map. Serializes as `"x,y"`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    /// Column index along the grid's X axis.
    pub x: i32,
    /// Row index along the grid's Y axis.
    pub y: i32,
}

impl Cell {
    /// Creates a cell coordinate from its column and row indices.
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Returns the cell as an `(x, y)` tuple.
    pub const fn tuple(self) -> (i32, i32) {
        (self.x, self.y)
    }
}

impl From<(i32, i32)> for Cell {
    fn from(v: (i32, i32)) -> Self {
        Self { x: v.0, y: v.1 }
    }
}

impl From<Cell> for (i32, i32) {
    fn from(c: Cell) -> Self {
        (c.x, c.y)
    }
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

impl Serialize for Cell {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CellVisitor;
        impl Visitor<'_> for CellVisitor {
            type Value = Cell;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a tile cell string \"x,y\"")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Cell, E> {
                let mut parts = v.split(',');
                let x = parts
                    .next()
                    .ok_or_else(|| E::custom("missing x coordinate"))?;
                let y = parts
                    .next()
                    .ok_or_else(|| E::custom("missing y coordinate"))?;
                if parts.next().is_some() {
                    return Err(E::custom("too many components in tile cell"));
                }
                let x = x
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| E::custom("invalid x coordinate"))?;
                let y = y
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| E::custom("invalid y coordinate"))?;
                Ok(Cell { x, y })
            }
        }
        deserializer.deserialize_str(CellVisitor)
    }
}

/// One placed tile. `sprite` is an embedded texture (serializable) drawn with UVs spanning the
/// cell; when absent the tile is a flat `color` rectangle.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    /// Flat fill color, and the tint multiplied with `sprite` when a texture is present.
    pub color: Color,
    /// When `true`, the tile blocks 2D physics bodies and stops tilemap raycasts.
    pub solid: bool,
    /// Optional embedded texture drawn with UVs spanning the cell; `None` draws a flat color.
    pub sprite: Option<Texture2D>,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            solid: false,
            sprite: None,
        }
    }
}

impl Tile {
    /// Flat colored, non-solid tile.
    pub fn colored(color: Color) -> Self {
        Self {
            color,
            solid: false,
            sprite: None,
        }
    }

    /// Flat colored solid tile.
    pub fn solid(color: Color) -> Self {
        Self {
            color,
            solid: true,
            sprite: None,
        }
    }

    /// Textured tile; `solid` defaults to false.
    pub fn with_sprite(mut self, sprite: Texture2D) -> Self {
        self.sprite = Some(sprite);
        self
    }

    /// Marks the tile as solid (blocks 2D physics and tilemap raycasts).
    pub fn with_solid(mut self, solid: bool) -> Self {
        self.solid = solid;
        self
    }

    pub(super) fn sanitized_tint(&self) -> Color {
        let f = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        Color::new(
            f(self.color.r),
            f(self.color.g),
            f(self.color.b),
            f(self.color.a),
        )
    }
}
