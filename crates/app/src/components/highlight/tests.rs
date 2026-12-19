use super::*;
use domain::document::PageIndex;
use domain::geometry::PageRect;
use domain::search::TextHighlight;

fn page() -> PageDescriptor {
    PageDescriptor {
        page_index: PageIndex(0),
        display_width_points: 612.0,
        display_height_points: 792.0,
    }
}

fn line(y: f32) -> PageRect {
    PageRect {
        x: 10.0,
        y,
        width: 100.0,
        height: 10.0,
    }
}

/// Three matches; the second wraps over two lines.
fn highlights() -> PageHighlightSet {
    PageHighlightSet {
        page_index: PageIndex(0),
        highlights: vec![
            TextHighlight {
                match_index: 0,
                page_rects: vec![line(10.0)],
            },
            TextHighlight {
                match_index: 1,
                page_rects: vec![line(100.0), line(112.0)],
            },
            TextHighlight {
                match_index: 2,
                page_rects: vec![line(200.0)],
            },
        ],
    }
}

fn marks(current: Option<usize>) -> Vec<bool> {
    highlight_boxes(&page(), &highlights(), current, 612, 792)
        .iter()
        .map(|b| b.current)
        .collect()
}

#[test]
fn only_the_boxes_of_the_current_match_are_marked() {
    assert_eq!(marks(Some(0)), vec![true, false, false, false]);
    assert_eq!(marks(Some(1)), vec![false, true, true, false]);
    assert_eq!(marks(Some(2)), vec![false, false, false, true]);
}

#[test]
fn no_current_match_on_this_page_marks_nothing() {
    assert_eq!(marks(None), vec![false; 4]);
    // an index the page does not have (the current match has no highlight, or is on another page)
    assert_eq!(marks(Some(7)), vec![false; 4]);
}

#[test]
fn the_boxes_are_the_image_space_rectangles_of_the_highlights() {
    let boxes = highlight_boxes(&page(), &highlights(), None, 1224, 1584);
    assert_eq!(boxes.len(), 4);
    assert_eq!(boxes[0].rect.x, 20.0); // 10 pt at 2 px per pt
    assert_eq!(boxes[0].rect.y, 20.0);
    assert_eq!(boxes[0].rect.width, 200.0);
}

#[test]
fn the_current_class_is_a_second_class_on_top_of_the_base_class() {
    assert_eq!(overlay_class(false), "highlight-overlay");
    assert_eq!(overlay_class(true), "highlight-overlay highlight-current");
}
