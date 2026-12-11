// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]
// Small fixed-size vector and matrix maths reads best with explicit indices.
#![allow(clippy::needless_range_loop)]
#![doc = include_str!("../README.md")]

pub mod airspeed;
pub mod atmosphere;
pub mod attitude;
pub mod bodies;
pub mod ephemeris;
pub mod error;
pub mod flight;
pub mod frames;
pub mod kepler;
pub mod lambert;
pub mod maneuver;
pub mod mission;
pub mod performance;
pub mod perturb;
pub mod rocket;
pub mod sgp4;
mod sgp4_deep;
pub mod timescales;
pub mod trim;
pub mod vec3;

pub use error::{AeroError, Result};
