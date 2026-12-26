//! The controllers a stack hands on: a name for each handle, and the
//! controllers that handle carries at each time.
//!
//! A handle is one joint's own controllers after the node that emitted it has
//! done its work — `agent-editor`'s R3 for where the joint is and SO3 for which
//! way it faces, each with the context its data is read in. A later node
//! anchors on a handle's position or basis at the time it is working on; an
//! editor can put a point on it.

use std::collections::BTreeMap;

use agent_editor::{Controller, DataEnum};
use glam::{Mat3, Vec3};

/// Every handle a stack has handed on, each with its samples in time order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controllers {
    handles: BTreeMap<String, Vec<(f64, Vec<Controller>)>>,
}

impl Controllers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Key a handle at `time`. A name a previous node already used is taken
    /// over at the times this one keys it, and keeps what it had at the others.
    pub fn insert(&mut self, name: impl Into<String>, time: f64, controllers: Vec<Controller>) {
        let samples = self.handles.entry(name.into()).or_default();
        match samples.binary_search_by(|(sample, _)| sample.total_cmp(&time)) {
            Ok(index) => samples[index].1 = controllers,
            Err(index) => samples.insert(index, (time, controllers)),
        }
    }

    /// The controllers a handle carries at `time`: the ones keyed there, or the
    /// ones it carried at the latest time before it. A handle no node has keyed
    /// yet has none.
    pub fn at(&self, name: &str, time: f64) -> Option<&[Controller]> {
        let samples = self.handles.get(name)?;
        let index = samples.partition_point(|(sample, _)| *sample <= time);
        samples
            .get(index.checked_sub(1)?)
            .map(|(_, controllers)| controllers.as_slice())
    }

    /// Every handle, with its samples in time order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[(f64, Vec<Controller>)])> {
        self.handles
            .iter()
            .map(|(name, samples)| (name.as_str(), samples.as_slice()))
    }

    pub fn is_empty(&self) -> bool {
        self.handles.is_empty()
    }

    pub fn len(&self) -> usize {
        self.handles.len()
    }

    /// Take over every sample of `other`; where both key the same handle at
    /// the same time, `other` is the later layer and wins.
    pub fn extend(&mut self, other: &Controllers) {
        for (name, samples) in &other.handles {
            for (time, controllers) in samples {
                self.insert(name.clone(), *time, controllers.clone());
            }
        }
    }
}

/// Where a handle is in the world: the end point of its R3 controller.
pub fn world_position(controllers: &[Controller]) -> Option<Vec3> {
    controllers
        .iter()
        .find_map(|controller| match controller.data {
            DataEnum::R3 { context, data } => Some(context.to_world(data.translation)),
            DataEnum::SO3 { .. } | DataEnum::R1 { .. } => None,
        })
}

/// Which way a handle faces: the world basis its SO3 controller stands for.
pub fn world_basis(controllers: &[Controller]) -> Option<Mat3> {
    controllers
        .iter()
        .find_map(|controller| match controller.data {
            DataEnum::SO3 { context, data } => Some(context.world(data.rotation.normalize())),
            DataEnum::R3 { .. } | DataEnum::R1 { .. } => None,
        })
}
