use super::*;

const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}
fn monitor(raw: Rect, virt: Rect) -> Monitor {
    Monitor {
        raw,
        virt,
        ..Monitor::default()
    }
}

#[test]
fn protocol_layout_and_empty_station() {
    assert_eq!(
        size_of::<Monitor>(),
        if cfg!(feature = "wine12") { 48 } else { 44 }
    );
    assert_eq!(size_of::<Point>(), 8);
    assert_eq!(std::mem::offset_of!(Monitor, flags), 32);
    assert_eq!(std::mem::offset_of!(Monitor, _dpi_fields), 36);
    // SAFETY: an empty station may have a null monitor array.
    unsafe {
        assert_eq!(arc_monitor_bounds(std::ptr::null(), 0, 1), Rect::default());
        assert_eq!(
            arc_monitor_for_rect(std::ptr::null(), 0, Rect::default(), 0),
            u32::MAX
        );
    }
}

#[test]
fn dpi_995_preserves_full_width_and_signed_rounding() {
    let p = Point { x: -3, y: 3 };
    assert_eq!(arc_dpi_point(p, 131_072, 65_536), Point { x: -2, y: 2 });
    let r = rect(i32::MIN, -7, i32::MAX, 41);
    assert_eq!(arc_dpi_rect(r, u32::MAX, u32::MAX), r);
    assert_eq!(
        arc_dpi_rect(r, 1, u32::MAX),
        rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX)
    );
}

#[test]
fn same_numerator_can_represent_different_scale_factors() {
    let from = Ratio { num: 192, den: 2 };
    let to = Ratio { num: 192, den: 1 };
    assert_eq!(
        arc_scale_point(Point { x: -100, y: 100 }, from, to),
        Point { x: -200, y: 200 }
    );
    assert_eq!(
        arc_scale_rect(rect(-11, -5, 5, 11), to, from),
        rect(-6, -3, 3, 6)
    );
    let invalid = Ratio { num: 1, den: 0 };
    let q = rect(-5, -5, 8, 8);
    assert_eq!(arc_scale_rect(q, invalid, to), q);
    assert_eq!(crate::TEST_ERROR.get(), INVALID_PARAMETER);
}

#[test]
fn dpi_matches_signed_rounding() -> Result<(), &'static str> {
    for src in [96, 120, 144, 168, 192] {
        for dst in [96, 120, 144, 168, 192] {
            let scale = Scale::new(Ratio { num: src, den: 1 }, Ratio { num: dst, den: 1 })
                .ok_or("valid ratio")?;
            for x in -32768..=32767 {
                let expected = (f64::from(x) * f64::from(dst) / f64::from(src)).round() as i32;
                assert_eq!(scale.coord(x), expected);
            }
        }
    }
    Ok(())
}

#[test]
fn handles_negative_origins_rotated_layout_and_gaps() {
    let left = monitor(rect(-2560, -200, 0, 1240), rect(-1280, -100, 0, 620));
    let main = monitor(rect(0, 0, 2940, 1912), rect(0, 0, 2940, 1912));
    let above = monitor(rect(200, -2040, 1280, -120), rect(200, -2040, 1280, -120));
    let clone = Monitor { flags: 2, ..main };
    let inactive = Monitor { flags: 4, ..above };
    let ms = [clone, inactive, left, main, above];
    assert_eq!(choose(&ms, rect(-1500, 0, 1000, 1000), Coordinates::Raw), 2);
    assert_eq!(
        choose(&ms, rect(-1500, 0, 1000, 1000), Coordinates::Virtual),
        3
    );
    assert_eq!(choose(&ms, rect(400, -60, 401, -59), Coordinates::Raw), 3);
    assert_eq!(choose(&ms, rect(400, -61, 401, -60), Coordinates::Raw), 4);
    assert_eq!(choose(&ms, rect(-1, 0, 1, 1), Coordinates::Virtual), 2);
    assert_eq!(choose(&ms, rect(0, 0, 1, 1), Coordinates::Virtual), 3);
    // SAFETY: the passed array contains exactly five valid initialized entries.
    unsafe {
        assert_eq!(
            arc_monitor_bounds(ms.as_ptr(), 5, 0),
            rect(-1280, -2040, 2940, 1912)
        );
        assert_eq!(
            arc_monitor_bounds(ms.as_ptr(), 5, 1),
            rect(-2560, -2040, 2940, 1912)
        );
    }
    assert_eq!(
        arc_raw_to_virtual(Point { x: -2001, y: -81 }, left.raw, left.virt),
        Point { x: -1001, y: -41 }
    );
    for x in -2560..=0 {
        assert_eq!(map_axis(x, -2560, 0, -2560, 0), x);
    }
}

#[test]
fn selection_does_not_wrap_at_extreme_coordinates() {
    let small = rect(0, 0, 100, 100);
    let huge = rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
    let ms = [monitor(small, small), monitor(huge, huge)];
    assert_eq!(choose(&ms, huge, Coordinates::Raw), 1);
    assert_eq!(map_axis(i32::MAX, 0, 1, i32::MIN, i32::MAX), i32::MAX);
    assert_eq!(map_axis(i32::MIN, 0, 1, i32::MIN, i32::MAX), i32::MIN);
    assert_eq!(map_axis(-20, 42, 42, 0, 10), -20);
    let invalid = monitor(Rect::default(), Rect::default());
    assert_eq!(choose(&[invalid], small, Coordinates::Virtual), u32::MAX);
}
