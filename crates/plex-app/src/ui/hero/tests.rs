//! The carousel's own rules as pure functions: which item comes next, when a
//! frame advances, and where its dots and arrows land.

use super::*;

#[test]
fn the_index_wraps_at_both_ends() {
    assert_eq!(next_index(0, 5), 1);
    assert_eq!(next_index(3, 5), 4);
    assert_eq!(next_index(4, 5), 0);
}

#[test]
fn a_carousel_of_one_has_nowhere_to_go() {
    assert_eq!(next_index(0, 1), 0);
    assert_eq!(next_index(0, 0), 0);
}

#[test]
fn a_pool_that_shrank_still_holds_the_item_on_screen() {
    assert_eq!(clamp_index(4, 5), 4);
    assert_eq!(clamp_index(4, 2), 1);
    assert_eq!(clamp_index(0, 0), 0);
}

#[test]
fn one_item_up_stays_up_its_whole_interval_then_resets() {
    let (elapsed, advanced) = advance(0.0, 3.0, 5, false, AUTO_ADVANCE_SECS);
    assert_eq!((elapsed, advanced), (3.0, false));
    let (elapsed, advanced) = advance(elapsed, 3.0, 5, false, AUTO_ADVANCE_SECS);
    assert_eq!((elapsed, advanced), (6.0, false));
    let (elapsed, advanced) = advance(elapsed, 3.0, 5, false, AUTO_ADVANCE_SECS);
    assert_eq!((elapsed, advanced), (0.0, true));
}

#[test]
fn hovering_the_hero_freezes_the_countdown() {
    let (elapsed, advanced) = advance(5.0, 8.0, 5, true, AUTO_ADVANCE_SECS);
    assert_eq!((elapsed, advanced), (5.0, false));
    // Released, it continues from where it stopped rather than from zero.
    let (elapsed, advanced) = advance(elapsed, 3.0, 5, false, AUTO_ADVANCE_SECS);
    assert_eq!((elapsed, advanced), (0.0, true));
}

#[test]
fn a_carousel_of_one_or_no_interval_counts_nothing() {
    assert_eq!(advance(4.0, 8.0, 1, false, AUTO_ADVANCE_SECS), (4.0, false));
    assert_eq!(advance(4.0, 8.0, 5, false, 0.0), (4.0, false));
}

#[test]
fn a_negative_frame_counts_as_no_time() {
    assert_eq!(
        advance(2.0, -9.0, 5, false, AUTO_ADVANCE_SECS),
        (2.0, false)
    );
}

#[test]
fn the_next_repaint_is_promised_for_the_rest_of_the_interval() {
    assert_eq!(
        repaint_after(3.0, 5, false, AUTO_ADVANCE_SECS),
        Some(5.0),
        "the rest of one interval"
    );
    assert!(
        repaint_after(7.9, 5, false, AUTO_ADVANCE_SECS)
            .is_some_and(|rest| (rest - 0.1).abs() < 1e-3),
        "a nearly-expired item repaints almost at once"
    );
    assert_eq!(repaint_after(3.0, 5, true, AUTO_ADVANCE_SECS), None);
    assert_eq!(repaint_after(3.0, 1, false, AUTO_ADVANCE_SECS), None);
}

#[test]
fn dots_line_up_left_to_right_inside_the_hero() {
    let hero = egui::Rect::from_min_size(egui::pos2(100.0, 40.0), egui::vec2(900.0, height(900.0)));
    let rects = dot_rects(hero, 3);
    assert_eq!(rects.len(), 3);
    for rect in &rects {
        assert!(hero.contains(rect.center()));
        assert_eq!(rect.width(), DOT_BOX);
    }
    assert!(rects
        .iter()
        .zip(rects.iter().skip(1))
        .all(|(earlier, later)| earlier.center().x < later.center().x));
    assert_eq!(
        rects.last().map(|rect| rect.center().x),
        Some(hero.max.x - DOT_INSET)
    );
}

/// The brightest art a server can send: the scrim alone has to carry the text.
const WHITE_ART: egui::Color32 = egui::Color32::WHITE;

#[test]
fn hero_text_holds_over_white_art_at_the_scrim_s_darkest_stop() {
    let darkest = bleed::Mask::Hero.scrim().first().map_or(0.0, |stop| stop.1);
    let palette = theme::SMOKE.palette;
    let ground = theme::mix(WHITE_ART, palette.window, darkest);
    let text = theme::contrast(palette.text, ground);
    assert!(text >= 4.5, "text {text:.2}:1");
    let secondary = theme::contrast(palette.secondary, ground);
    assert!(secondary >= 3.0, "secondary {secondary:.2}:1");
}

#[test]
fn the_hero_takes_its_share_of_the_window_within_bounds() {
    assert_eq!(height(900.0), 540.0);
    assert!((height(800.0) - 480.0).abs() < 0.01);
    assert_eq!(height(2160.0), 560.0);
}

#[test]
fn a_short_window_keeps_the_first_shelf_in_view() {
    // The smallest window the host allows is 560 points tall: the hero gives
    // way so the shelf's title and the top of its cards still show.
    assert_eq!(height(560.0), 360.0);
    assert!(560.0 - height(560.0) >= 200.0);
    // Shorter still (a tiled or snapped window), the hero keeps its floor.
    assert_eq!(height(300.0), 360.0);
    assert_eq!(height(0.0), 360.0);
    assert_eq!(height(f32::NAN), 360.0);
    // It never shrinks as the window grows.
    let mut last = 0.0;
    for h in (300..2400).step_by(20) {
        let now = height(h as f32);
        assert!(now >= last, "{h}: {now} < {last}");
        last = now;
    }
}

#[test]
fn the_mask_keeps_the_top_right_and_fades_the_left_and_bottom() {
    assert_eq!(bleed::Mask::Hero.alpha(0.82, 0.22), 1.0);
    assert_eq!(bleed::Mask::Hero.alpha(0.0, 1.0), 0.0);
    assert!(bleed::Mask::Hero.alpha(0.3, 0.5) < bleed::Mask::Hero.alpha(0.7, 0.3));
}

#[test]
fn time_left_reads_hours_and_minutes() {
    assert_eq!(home::time_left(22), "22 min left");
    assert_eq!(home::time_left(70), "1h 10m left");
}

#[test]
fn wide_windows_crop_the_art_from_the_bottom_so_heads_stay() {
    // 16:9 art across a maximised 2000 x 780 hero keeps the full top edge.
    let uv = bleed::art_uv(egui::vec2(3840.0, 2160.0), egui::vec2(2000.0, 780.0));
    assert_eq!(uv.min.y, 0.0);
    assert!(uv.max.y < 1.0);
    assert!((uv.width() - 1.0).abs() < 1e-6);
}

#[test]
fn the_summary_gives_way_in_a_short_hero() {
    use super::block::summary_rows;
    // Title, meta line, buttons and the source line, as a plain-title hero has.
    let fixed = [44.0, 22.0, 0.0, 44.0, 14.0];
    // A tall hero has room for all three lines.
    assert_eq!(summary_rows(460.0, &fixed, 20.0), 3);
    // The floor height (360) less the top and bottom room still fits them.
    assert_eq!(summary_rows(360.0 - 64.0 - 36.0, &fixed, 20.0), 3);
    // A logo in place of the title leaves fewer, then none.
    let logo = [140.0, 22.0, 20.0, 44.0, 14.0];
    assert!(summary_rows(260.0, &logo, 20.0) < 3);
    assert_eq!(summary_rows(200.0, &logo, 20.0), 0);
    // A broken measure falls back to the full summary rather than hiding it.
    assert_eq!(summary_rows(f32::NAN, &fixed, 20.0), 3);
    assert_eq!(summary_rows(400.0, &fixed, 0.0), 3);
}
