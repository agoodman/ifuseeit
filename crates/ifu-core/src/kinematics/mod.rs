//! Gas kinematics: the Hα velocity map and the rotating-disk fit.

pub mod disk_fit;
pub mod velocity_map;

pub use disk_fit::{
    DiskFit, FitStatus, Inclination, RotationOpts, RotationResult, fit_rotation,
    inclination_from_axis_ratio,
};
pub use velocity_map::{VelocityMap, VelocityMapOpts, velocity_map};
