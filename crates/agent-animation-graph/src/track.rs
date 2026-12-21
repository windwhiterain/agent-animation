//! A configuration value over clip time.
//!
//! A node's angle, weight, offset or direction is a track: a curve through its
//! keys, held at the first before them and at the last after them. One key is a
//! constant. In JSON a track is either the bare value or a list of
//! `[time, value]` pairs rising in time.
//!
//! The curve is drawn one component at a time, as the cubic Hermite segment
//! between two keys whose slopes are those of the curve through the keys
//! around them: it keeps the velocity it has through every key, so a motion
//! keyed at several times flows instead of stopping at each of them, and it
//! stays between the values it is keyed at, so a weight never leaves the range
//! its keys give it. A track of two keys is the smoothstep between them.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A value a track can draw a curve through, one component at a time.
pub trait Curve: Copy {
    /// The value's components, and how many of them the type has; the rest of
    /// the array is zero.
    fn components(&self) -> ([f32; 3], usize);

    /// The value whose components are `components`, as many as the type has.
    fn from_components(components: [f32; 3]) -> Self;
}

impl Curve for f32 {
    fn components(&self) -> ([f32; 3], usize) {
        ([*self, 0.0, 0.0], 1)
    }

    fn from_components(components: [f32; 3]) -> Self {
        components[0]
    }
}

impl Curve for [f32; 3] {
    fn components(&self) -> ([f32; 3], usize) {
        (*self, 3)
    }

    fn from_components(components: [f32; 3]) -> Self {
        components
    }
}

/// A value over clip time. Always holds at least one key.
#[derive(Clone, Debug, PartialEq)]
pub struct Track<V> {
    keys: Vec<(f64, V)>,
}

impl<V: Curve> Track<V> {
    /// The same value at every time.
    pub fn held(value: V) -> Self {
        Self {
            keys: vec![(0.0, value)],
        }
    }

    /// The value at each key, on the curve through them. The keys must rise in
    /// time; an empty list is not a track.
    pub fn through(keys: impl Into<Vec<(f64, V)>>) -> Self {
        let keys = keys.into();
        assert!(!keys.is_empty(), "a track needs at least one key");
        assert!(
            keys.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "a track's keys must rise in time"
        );
        Self { keys }
    }

    /// The keys, in order.
    pub fn keys(&self) -> &[(f64, V)] {
        &self.keys
    }

    /// The value at `time`.
    pub fn at(&self, time: f64) -> V {
        let keys = self.keys.as_slice();
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            unreachable!("a track always holds a key")
        };
        if time <= first.0 {
            return first.1;
        }
        if time >= last.0 {
            return last.1;
        }
        let upper = keys.partition_point(|(key, _)| *key <= time);
        let (from, value) = keys[upper - 1];
        let (to, next) = keys[upper];
        let span = (to - from) as f32;
        let x = ((time - from) / (to - from)) as f32;
        let (squared, cubed) = (x * x, x * x * x);
        // The cubic Hermite segment between the two keys.
        let (start, start_slope) = (2.0 * cubed - 3.0 * squared + 1.0, cubed - 2.0 * squared + x);
        let (end, end_slope) = (3.0 * squared - 2.0 * cubed, cubed - squared);
        let (value, count) = value.components();
        let (next, _) = next.components();
        let mut components = [0.0; 3];
        for index in 0..count {
            components[index] = start * value[index]
                + start_slope * span * slope(keys, upper - 1, index)
                + end * next[index]
                + end_slope * span * slope(keys, upper, index);
        }
        V::from_components(components)
    }
}

/// The slope of component `index` at `key`, per time code: zero at the track's
/// two ends, where the value is held, and between them the mean of the two
/// secants either side of the key that keeps the curve between its keys —
/// zero where the secants disagree or either of them is flat, so a peak and a
/// hold stay a peak and a hold.
fn slope<V: Curve>(keys: &[(f64, V)], key: usize, index: usize) -> f32 {
    if key == 0 || key + 1 >= keys.len() {
        return 0.0;
    }
    let (before, here, after) = (&keys[key - 1], &keys[key], &keys[key + 1]);
    let before_span = (here.0 - before.0) as f32;
    let after_span = (after.0 - here.0) as f32;
    let left = (here.1.components().0[index] - before.1.components().0[index]) / before_span;
    let right = (after.1.components().0[index] - here.1.components().0[index]) / after_span;
    if left * right <= 0.0 {
        return 0.0;
    }
    let (left_weight, right_weight) = (
        2.0 * after_span + before_span,
        after_span + 2.0 * before_span,
    );
    (left_weight + right_weight) / (left_weight / left + right_weight / right)
}

impl<V: Curve + Serialize> Serialize for Track<V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.keys.as_slice() {
            [(_, value)] => value.serialize(serializer),
            keys => keys.serialize(serializer),
        }
    }
}

impl<'de, V: Curve + Deserialize<'de>> Deserialize<'de> for Track<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr<V> {
            Held(V),
            Through(Vec<(f64, V)>),
        }
        match Repr::<V>::deserialize(deserializer)? {
            Repr::Held(value) => Ok(Self::held(value)),
            Repr::Through(keys) => {
                if keys.is_empty() {
                    return Err(D::Error::custom("a track needs at least one key"));
                }
                if !keys.windows(2).all(|pair| pair[0].0 < pair[1].0) {
                    return Err(D::Error::custom("a track's keys must rise in time"));
                }
                Ok(Self { keys })
            }
        }
    }
}
