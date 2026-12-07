use super::*;

fn settings_with(scale: f32, pages: PagesPerRowPreference, numbers: bool) -> AppSettingsV1 {
    let mut s = AppSettingsV1::default();
    s.viewer.default_scale = scale;
    s.viewer.pages_per_row = pages;
    s.viewer.show_page_numbers = numbers;
    s
}

#[test]
fn nothing_is_set_when_the_choices_are_already_in_the_settings() {
    let s = settings_with(1.4, PagesPerRowPreference::Fixed(3), true);
    assert_eq!(
        with_viewer_choices(&s, 1.4, &PagesPerRowPreference::Fixed(3), true),
        None
    );
}

#[test]
fn a_new_scale_is_the_scale_of_the_next_document() {
    // open document A (launch scale 1.0), change the scale, go Back, open document B
    let launch = AppSettingsV1::default();
    let after_a = with_viewer_choices(&launch, 1.6, &PagesPerRowPreference::Auto, false)
        .expect("a changed scale is set");
    assert_eq!(after_a.viewer.default_scale, 1.6);
}

#[test]
fn only_the_three_viewer_choices_change() {
    let mut s = settings_with(1.0, PagesPerRowPreference::Auto, false);
    s.ui.locale = Some("ja".into());
    s.privacy.show_full_path_in_title = true;
    s.viewer.zoom_overlay_scale = 3.3;
    s.window.width = Some(1280);
    let next = with_viewer_choices(&s, 2.0, &PagesPerRowPreference::Fixed(4), true).unwrap();

    let mut expected = s.clone();
    expected.viewer.default_scale = 2.0;
    expected.viewer.pages_per_row = PagesPerRowPreference::Fixed(4);
    expected.viewer.show_page_numbers = true;
    assert_eq!(next, expected);
}

#[test]
fn each_of_the_three_choices_alone_is_noticed() {
    let s = settings_with(1.0, PagesPerRowPreference::Auto, false);
    assert!(with_viewer_choices(&s, 1.2, &PagesPerRowPreference::Auto, false).is_some());
    assert!(with_viewer_choices(&s, 1.0, &PagesPerRowPreference::Fixed(2), false).is_some());
    assert!(with_viewer_choices(&s, 1.0, &PagesPerRowPreference::Auto, true).is_some());
}
