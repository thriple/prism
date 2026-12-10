//! Prism's modelling operations, on a [`prism_topo::Model`]:
//!
//! - [`sticky`]: points and segments that snap, split and close faces, and
//!   coplanar faces that never overlap (PLAN 1.9).
//! - [`pushpull`]: Push/Pull of a face.
//! - [`transform`]: move, rotate and scale, keeping faces planar, then weld.
//! - [`select`]: erase, duplicate, and what is connected.
//! - [`check`]: the rules every model must satisfy, for tests.
//!
//! All of it is pure: no clock, no randomness, ordered iteration.

pub mod approx;
mod band;
pub mod boolean;
pub mod bridge;
mod budget;
pub mod cage;
pub mod check;
pub mod compensate;
pub mod convert;
pub mod crossing;
pub mod curves;
pub mod cut;
pub mod deform;
pub mod draft;
pub mod fillet;
pub mod follow;
pub mod health;
pub mod hole;
pub mod intersect;
pub mod loft;
mod meet;
pub mod offset;
pub mod opening;
pub mod primitives;
pub mod pushpull;
pub mod radius;
pub mod reach;
mod regions;
mod rolling;
pub mod round;
pub mod rounds;
pub mod select;
pub mod settle;
mod shell;
pub mod shelling;
pub mod sides;
pub mod soften;
pub mod solid;
pub mod sticky;
pub mod subd;
pub mod sweep;
pub mod taper;
pub mod text;
pub mod thicken;
pub mod tire;
pub mod transform;
pub mod trim;
pub mod unfold;
pub mod validate;

pub use pushpull::push_pull;
pub use select::{Selection, connected, duplicate, remove};
pub use sticky::{
    add_arc, add_circle, add_pie, add_polygon, add_rect, add_segment, add_spline, face_at,
    insert_point, vertex_at,
};
