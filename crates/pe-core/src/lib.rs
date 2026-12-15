//! `pe-core`: the viewer model, with no GUI and no PDF engine dependency.
//!
//! Everything here is plain data and arithmetic so it can be unit-tested
//! quickly and reused by any front end (the egui app, the CLI, tests).

pub mod cache;
pub mod geom;
pub mod layout;
pub mod pages;
pub mod recent;
pub mod rotation;
pub mod selection;
pub mod zoom;

pub use cache::LruCache;
pub use geom::{pixel_extent, tile_grid, tiles_in_view, PixelRect};
pub use layout::{Layout, LayoutMode, PageSlot};
pub use recent::{RecentFile, RecentFiles};
pub use rotation::Rotation;
pub use selection::{Selection, TextPos};
pub use zoom::{FitMode, Zoom};
