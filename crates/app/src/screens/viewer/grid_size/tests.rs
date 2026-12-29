use super::*;

#[test]
fn a_content_box_is_rounded_to_whole_pixels() {
    assert_eq!(usable_size(952.0, 566.0), Some((952, 566)));
    assert_eq!(usable_size(951.6, 565.4), Some((952, 565)));
}

#[test]
fn a_collapsed_or_hidden_element_is_not_a_size() {
    assert_eq!(usable_size(0.0, 0.0), None);
    assert_eq!(usable_size(952.0, 0.0), None);
    assert_eq!(usable_size(0.4, 566.0), None, "rounds to 0");
    assert_eq!(usable_size(-5.0, 100.0), None);
    assert_eq!(usable_size(f64::NAN, 100.0), None);
    assert_eq!(usable_size(100.0, f64::INFINITY), None);
}

// RFC 041 § 5.3: 100-125 ms until the new tiles arrived, largest 154 ms; a settle time below that would
// re-flow again before the last re-flow has arrived. Checked when the crate compiles.
const _: () = assert!(GRID_SETTLE_MS >= 154);

#[test]
fn the_settle_time_is_the_one_of_the_rfc() {
    assert_eq!(GRID_SETTLE_MS, 200);
}
