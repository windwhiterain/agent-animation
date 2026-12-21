//! Per-vertex influence reduction: keep everything up to the hard cap, then
//! normalise. No top-four truncation.

use crate::diagnostics::ImportError;
use crate::{MAX_INFLUENCES, Truncation};

/// One vertex's (or one rigid element's) joint influences after reduction.
#[derive(Clone, Debug, PartialEq)]
pub struct ReducedInfluences {
    /// One joint index per kept influence, in the skeleton's joint order.
    pub indices: Vec<u16>,
    /// Normalised weights, parallel to `indices` and summing to 1.
    pub weights: Vec<f32>,
    /// Set when the input had more influences than the cap allowed.
    pub truncated: Option<Truncation>,
}

/// Validate one element's influences, drop the lightest ones beyond `limit`,
/// and normalise what is left.
///
/// `limit` is clamped to `1..=MAX_INFLUENCES`. Lengths must match, weights must
/// be finite and non-negative with a positive total, and indices must be
/// non-negative and fit in a `u16`.
pub fn reduce_influences(
    indices: &[i32],
    weights: &[f64],
    limit: u8,
) -> Result<ReducedInfluences, ImportError> {
    if indices.len() != weights.len() {
        return Err(ImportError::Influences(format!(
            "{} joint indices against {} weights",
            indices.len(),
            weights.len()
        )));
    }
    if indices.is_empty() {
        return Err(ImportError::Influences("no influences at all".into()));
    }
    let limit = limit.clamp(1, MAX_INFLUENCES) as usize;

    let mut pairs = Vec::with_capacity(indices.len());
    for (index, weight) in indices.iter().zip(weights) {
        if *index < 0 || *index > i32::from(u16::MAX) {
            return Err(ImportError::Influences(format!(
                "joint index {index} is out of range"
            )));
        }
        if !weight.is_finite() || *weight < 0.0 {
            return Err(ImportError::Influences(format!(
                "weight {weight} is not usable"
            )));
        }
        pairs.push((*index, *weight));
    }

    // Heaviest first; ties by index so the result is deterministic.
    pairs.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(left.0.cmp(&right.0))
    });

    let truncated = if pairs.len() > limit {
        let original = u8::try_from(pairs.len()).unwrap_or(u8::MAX);
        let dropped_max_weight = pairs[limit].1 as f32;
        pairs.truncate(limit);
        Some(Truncation {
            original,
            kept: limit as u8,
            dropped_max_weight,
        })
    } else {
        None
    };

    let sum: f64 = pairs.iter().map(|(_, weight)| *weight).sum();
    if !(sum > 0.0) {
        return Err(ImportError::Influences(
            "influence weights sum to zero".into(),
        ));
    }

    Ok(ReducedInfluences {
        indices: pairs.iter().map(|(index, _)| *index as u16).collect(),
        weights: pairs
            .iter()
            .map(|(_, weight)| (*weight / sum) as f32)
            .collect(),
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_influence_within_the_cap() {
        let reduced = reduce_influences(&[3, 7], &[0.75, 0.25], MAX_INFLUENCES).unwrap();
        assert_eq!(reduced.indices, vec![3, 7]);
        assert_eq!(reduced.weights, vec![0.75, 0.25]);
        assert_eq!(reduced.truncated, None);
    }

    #[test]
    fn ten_influences_survive_untouched() {
        let indices: Vec<i32> = (0..10).collect();
        let weights = vec![1.0; 10];
        let reduced = reduce_influences(&indices, &weights, MAX_INFLUENCES).unwrap();
        assert_eq!(reduced.indices.len(), 10);
        assert_eq!(reduced.truncated, None);
        for weight in &reduced.weights {
            assert!((weight - 0.1).abs() < 1.0e-6, "{weight}");
        }
    }

    #[test]
    fn seventeen_influences_keep_the_heaviest_sixteen() {
        let indices: Vec<i32> = (0..17).collect();
        // Joint 0 is the heaviest (17), joint 16 the lightest (1).
        let weights: Vec<f64> = (0..17).map(|index| 17.0 - index as f64).collect();
        let reduced = reduce_influences(&indices, &weights, MAX_INFLUENCES).unwrap();

        assert_eq!(reduced.indices.len(), 16);
        assert_eq!(reduced.indices.first(), Some(&0));
        assert_eq!(reduced.indices.last(), Some(&15));
        let truncation = reduced.truncated.expect("truncated");
        assert_eq!(truncation.original, 17);
        assert_eq!(truncation.kept, 16);
        assert!((truncation.dropped_max_weight - 1.0).abs() < 1.0e-6);
        let sum: f32 = reduced.weights.iter().sum();
        assert!((sum - 1.0).abs() < 1.0e-5, "{sum}");
        // 17 out of 17+16+...+2 = 152.
        assert!((reduced.weights[0] - 17.0 / 152.0).abs() < 1.0e-6);
    }

    #[test]
    fn renormalises_weights_that_do_not_sum_to_one() {
        let reduced = reduce_influences(&[0, 1, 2], &[2.0, 1.0, 1.0], MAX_INFLUENCES).unwrap();
        assert_eq!(reduced.weights, vec![0.5, 0.25, 0.25]);
    }

    #[test]
    fn rejects_unusable_weights() {
        assert!(reduce_influences(&[0], &[-1.0], MAX_INFLUENCES).is_err());
        assert!(reduce_influences(&[0], &[f64::NAN], MAX_INFLUENCES).is_err());
        assert!(reduce_influences(&[0, 1], &[0.0, 0.0], MAX_INFLUENCES).is_err());
        assert!(reduce_influences(&[0, 1], &[1.0], MAX_INFLUENCES).is_err());
        assert!(reduce_influences(&[0], &[1.0], MAX_INFLUENCES).is_ok());
    }
}
