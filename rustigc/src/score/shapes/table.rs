// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Table of the geometries that the crate scores, found by [`ShapeSpec`].
//!
//! A ruleset gets a shape only from this table, so it can name only the monomorphisations in the
//! `shapes!` list.

use super::balanced::BalancedCircuit;
use super::closed::ClosedCircuit;
use super::polyline::OpenPolyline;
use super::{Shape, ShapeKind, ShapeSpec};

/// One geometry of the table. All its fields come from one [`ShapeKind`] type, so they cannot
/// disagree.
#[derive(Debug)]
pub struct ShapeDef {
    /// Name of the geometry in a ruleset.
    pub spec: ShapeSpec,
    /// Number of ranges that the search splits.
    pub cardinality: usize,
    /// `true` if the geometry has a closing leg. A variant has a closing if and only if this is
    /// `true`.
    pub closes: bool,
    /// Instance of the geometry.
    pub shape: &'static dyn Shape,
}

/// Builds [`SHAPES`] from a list of types. The read of `CARDINALITY` here runs its assert at build
/// time.
macro_rules! shapes {
    ($( $ty:ty ),* $(,)?) => {
        /// Geometries that a ruleset can name.
        pub static SHAPES: &[ShapeDef] = &[
            $(
                ShapeDef {
                    spec: <$ty as ShapeKind>::SPEC,
                    cardinality: <$ty as ShapeKind>::CARDINALITY,
                    closes: <$ty as ShapeKind>::CLOSES,
                    shape: &<$ty as ShapeKind>::NEW,
                },
            )*
        ];
    };
}

shapes! {
    OpenPolyline<2>,
    OpenPolyline<3>,
    OpenPolyline<4>,
    OpenPolyline<5>,
    ClosedCircuit<2>,
    ClosedCircuit<3>,
    BalancedCircuit<3, 280>,
}

/// Returns the geometry with the name `spec`, or `None` if this build does not have it.
pub fn by_spec(spec: ShapeSpec) -> Option<&'static ShapeDef> {
    SHAPES.iter().find(|def| def.spec == spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With two entries for one spec, `by_spec` returns the first in list order.
    #[test]
    fn shapes_specs_unique() {
        for (i, def) in SHAPES.iter().enumerate() {
            assert!(
                !SHAPES[..i].iter().any(|other| other.spec == def.spec),
                "{:?} is listed twice",
                def.spec
            );
        }
    }

    /// `by_spec` finds each listed geometry by its spec.
    #[test]
    fn shapes_reachable_by_spec() {
        for def in SHAPES {
            let found =
                by_spec(def.spec).expect("listed shape unreachable by its own spec");
            assert_eq!(found.spec, def.spec);
        }
    }
}
