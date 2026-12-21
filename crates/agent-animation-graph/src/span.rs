//! The stretches of clip time something is in force in.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::animation::TIME_EPSILON;
use crate::node::GraphError;

/// The stretches of clip time a constraint is in force in: closed spans
/// `[start, end]`, rising and not overlapping. In JSON a list of spans, each a
/// `[start, end]` pair. A constraint nobody gave spans is in force at every
/// time, and so is one whose list is empty; a constraint is not in force
/// outside its spans, and there it is not a target either — it is absent, and
/// the joint is free.
///
/// A span is a step, not a blend: a foot leaves the ground between two sampled
/// times and is planted again between two others.
#[derive(Clone, Debug, PartialEq)]
pub struct Spans(Vec<(f64, f64)>);

impl Spans {
    /// Every time.
    pub fn always() -> Self {
        Self(Vec::new())
    }

    /// The given spans. Each must be finite and rise from its start to its
    /// end, and each must start no earlier than the one before it ends. No
    /// spans is every time.
    pub fn new(spans: impl Into<Vec<(f64, f64)>>) -> Result<Self, GraphError> {
        let spans = spans.into();
        let ordered = spans.iter().all(|(start, end)| {
            start.is_finite() && end.is_finite() && start <= end
        });
        let apart = spans
            .windows(2)
            .all(|pair| pair[0].1 <= pair[1].0 + TIME_EPSILON);
        if !ordered || !apart {
            return Err(GraphError::Config(
                "spans must be finite, rise from start to end, and follow one another".to_owned(),
            ));
        }
        Ok(Self(spans))
    }

    /// Whether this is every time.
    pub fn is_always(&self) -> bool {
        self.0.is_empty()
    }

    /// The spans, in order. Empty where this is every time.
    pub fn spans(&self) -> &[(f64, f64)] {
        &self.0
    }

    /// Whether `time` falls in a span.
    pub fn contains(&self, time: f64) -> bool {
        self.0.is_empty()
            || self
                .0
                .iter()
                .any(|(start, end)| *start - TIME_EPSILON <= time && time <= *end + TIME_EPSILON)
    }
}

impl Serialize for Spans {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Spans {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let spans = Vec::<(f64, f64)>::deserialize(deserializer)?;
        Self::new(spans).map_err(D::Error::custom)
    }
}
