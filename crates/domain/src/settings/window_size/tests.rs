use super::*;

#[test]
fn at_scale_one_the_logical_size_is_the_physical_size() {
    assert_eq!(logical_window_size(1200, 800, 1.0), Some((1200, 800)));
}

#[test]
fn the_scale_factor_is_applied_once() {
    // a 2x display: the window API says 2400 x 1600 physical; the window is 1200 x 800 logical
    assert_eq!(logical_window_size(2400, 1600, 2.0), Some((1200, 800)));
    // 125 %
    assert_eq!(logical_window_size(1500, 1000, 1.25), Some((1200, 800)));
    // 150 %: a fraction is rounded, not truncated
    assert_eq!(logical_window_size(1801, 1201, 1.5), Some((1201, 801)));
    assert_eq!(logical_window_size(1800, 1200, 1.5), Some((1200, 800)));
}

#[test]
fn the_round_trip_with_the_size_the_app_applies_is_stable() {
    // main.rs applies LogicalSize(w, h); the window API then reports physical = logical x scale
    // (rounded to whole pixels). Reading it back must give the same logical size.
    for scale in [1.0_f64, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
        for (w, h) in [
            (1200u32, 800u32),
            (1000, 700),
            (1366, 768),
            (400, 300),
            (1917, 1083),
        ] {
            let physical = (f64::from(w) * scale).round() as u32;
            let physical_h = (f64::from(h) * scale).round() as u32;
            assert_eq!(
                logical_window_size(physical, physical_h, scale),
                Some((w, h)),
                "{w}x{h} at {scale}"
            );
        }
    }
}

#[test]
fn a_window_that_is_not_laid_out_is_not_a_size() {
    assert_eq!(logical_window_size(0, 0, 1.0), None);
    assert_eq!(logical_window_size(1200, 99, 1.0), None);
    assert_eq!(logical_window_size(99, 800, 1.0), None);
    assert_eq!(logical_window_size(100, 100, 1.0), Some((100, 100)));
    // small only after the scale factor is taken out
    assert_eq!(logical_window_size(150, 150, 2.0), None);
}

#[test]
fn a_scale_factor_that_is_not_a_positive_number_is_not_used() {
    assert_eq!(logical_window_size(1200, 800, 0.0), None);
    assert_eq!(logical_window_size(1200, 800, -1.0), None);
    assert_eq!(logical_window_size(1200, 800, f64::NAN), None);
    assert_eq!(logical_window_size(1200, 800, f64::INFINITY), None);
}

#[test]
fn only_a_size_that_differs_from_the_stored_one_is_written() {
    let stored = WindowSettings {
        width: Some(1000),
        height: Some(700),
        maximized: false,
    };
    assert_eq!(window_size_to_save(&stored, (1000, 700)), None);
    assert_eq!(window_size_to_save(&stored, (1001, 700)), Some((1001, 700)));
    assert_eq!(window_size_to_save(&stored, (1000, 701)), Some((1000, 701)));
}

#[test]
fn nothing_stored_means_any_size_is_new() {
    assert_eq!(
        window_size_to_save(&WindowSettings::default(), (1200, 800)),
        Some((1200, 800))
    );
}
