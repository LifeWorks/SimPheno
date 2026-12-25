//! UB-147 (fixed): `local_influence_map_of_json` returns the components in
//! the order `local_influence_map_to_json` takes them (accuracy, total, bwd,
//! fwd, origin, map), so decoding and re-encoding a local influence map (as
//! the switchman does) keeps its two radii.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_kasa::public_data::{AccuracyLevel, InfluenceMap};
use kappa_kasa::public_data_json::{local_influence_map_of_json, local_influence_map_to_json};

#[test]
fn ub147_round_trip_keeps_fwd_and_bwd() {
    let im = InfluenceMap { nodes: vec![], positive: Default::default(), negative: Default::default() };
    for (bwd, fwd) in [(Some(2), Some(1)), (Some(1), None), (None, Some(3))] {
        let j = local_influence_map_to_json(AccuracyLevel::Low, 7, bwd, fwd, &None, &im);
        let text = j.to_compact_string();
        let (a, total, bwd2, fwd2, origin, map) = local_influence_map_of_json(&j).unwrap();
        assert_eq!((a, total, bwd2, fwd2), (AccuracyLevel::Low, 7, bwd, fwd), "{text}");
        let j2 = local_influence_map_to_json(a, total, bwd2, fwd2, &origin, &map);
        assert_eq!(j2.to_compact_string(), text);
    }
    // the fields themselves
    let j = local_influence_map_to_json(AccuracyLevel::Low, 7, Some(2), Some(1), &None, &im);
    let text = j.to_compact_string();
    assert!(text.contains(r#""fwd":1"#) && text.contains(r#""bwd":2"#), "{text}");
}
