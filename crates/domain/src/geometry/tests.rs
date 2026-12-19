use crate::geometry::PageRect;

#[test]
fn edges_are_top_left_origin_with_y_down() {
    let r = PageRect {
        x: 10.0,
        y: 20.0,
        width: 30.0,
        height: 5.0,
    };
    assert_eq!(r.right(), 40.0);
    assert_eq!(r.bottom(), 25.0);
}

#[test]
fn the_bounding_rectangle_holds_all_rectangles_and_nothing_more() {
    use crate::geometry::bounding_rect;
    let rect = |x, y, width, height| PageRect {
        x,
        y,
        width,
        height,
    };
    assert_eq!(bounding_rect(&[]), None);
    assert_eq!(
        bounding_rect(&[rect(5.0, 6.0, 7.0, 8.0)]),
        Some(rect(5.0, 6.0, 7.0, 8.0))
    );
    assert_eq!(
        bounding_rect(&[rect(100.0, 50.0, 10.0, 5.0), rect(20.0, 70.0, 30.0, 6.0)]),
        Some(rect(20.0, 50.0, 90.0, 26.0))
    );
}
