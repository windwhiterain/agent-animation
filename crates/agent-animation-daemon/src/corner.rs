//! What a corner in a trajectory is: the sample where the velocity steps out
//! of the steps around it. A step size says how far a joint moved between two
//! frames; it cannot tell a curve from a polyline. The corner is the change of
//! speed at one sample measured against the changes on either side of it, so
//! it is large where the velocity breaks and small where the acceleration runs
//! on smoothly.

use glam::Vec3;

/// One interior sample of a trajectory, against the two samples on either
/// side of it.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    /// Where in the points read this corner is: the first and last two samples
    /// of a trajectory have none.
    pub at: usize,
    /// How far the change of speed stands out of the changes around it: zero
    /// for a curve, and as large as the change itself where the velocity
    /// breaks.
    pub spike: f32,
    /// How much the speed changed at this sample, whatever it is: large all
    /// the way through a fast stretch, because the joint is accelerating
    /// there.
    pub change: f32,
    /// The speed into the sample, and the speed out of it.
    pub before: f32,
    pub after: f32,
}

/// Every interior sample of `points`. Five points give the step at the middle
/// one and the steps on either side of it, which is what a spike is measured
/// against.
pub fn corners(points: &[Vec3]) -> Vec<Corner> {
    points
        .windows(5)
        .enumerate()
        .map(|(step, window)| {
            let steps = window
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .collect::<Vec<Vec3>>();
            let changes = steps
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .collect::<Vec<Vec3>>();
            Corner {
                at: step + 2,
                spike: (changes[1] - (changes[0] + changes[2]) * 0.5).length(),
                change: changes[1].length(),
                before: steps[1].length(),
                after: steps[2].length(),
            }
        })
        .collect()
}
