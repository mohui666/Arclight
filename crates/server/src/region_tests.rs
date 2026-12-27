use super::*;

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

#[test]
fn wire_layout_and_request_validation() {
    assert_eq!(size_of::<Rect>(), 16);
    assert_eq!(size_of::<Ratio>(), 4);
    let r = rect(1, 1, 3, 3);
    for malformed in [
        vec![rect(4, 1, 3, 2)],
        vec![r, rect(2, 1, 5, 3)],
        vec![r, rect(3, 1, 5, 3)],
        vec![r, rect(5, 1, 6, 2)],
        vec![r, rect(4, 2, 6, 4)],
        vec![r, rect(0, 0, 1, 1)],
    ] {
        assert_eq!(Region::decode(&malformed), Err(INVALID_PARAMETER));
    }
    assert_eq!(Region::decode(&[Rect::default()]), Region::decode(&[]));
    let mut len = 64;
    let empty = Region::default();
    let _point = arc_region_data(&empty, &mut len);
    assert_eq!(len, 0);
}

#[test]
fn asymmetric_bands_keep_width_after_two_mirrors() -> Result<(), u32> {
    let data = [
        rect(1, 0, 5, 7),
        rect(9, 0, 11, 7),
        rect(0, 10, 2, 12),
        rect(8, 10, 9, 12),
        rect(17, 10, 20, 12),
    ];
    let mut region = Region::decode(&data)?;
    mirror_region(&rect(40, 0, 60, 12), &mut region);
    assert_eq!(
        region.rects,
        [
            rect(9, 0, 11, 7),
            rect(15, 0, 19, 7),
            rect(0, 10, 3, 12),
            rect(11, 10, 12, 12),
            rect(18, 10, 20, 12)
        ]
    );
    region.mirror(20);
    assert_eq!(region, Region::decode(&data)?);
    Ok(())
}

#[test]
fn dpi_rounding_and_collapsed_spans() -> Result<(), u32> {
    let mut r = Region::decode(&[rect(-5, -3, -1, 3), rect(0, -3, 6, 3), rect(9, 4, 10, 5)])?;
    let one = Ratio { num: 1, den: 1 };
    scale_region(&mut r, Ratio { num: 2, den: 1 }, one);
    assert_eq!(r.rects, [rect(-3, -2, -1, 2), rect(0, -2, 3, 2)]);
    assert_eq!(r.bounds, rect(-3, -2, 3, 2));
    scale_region(&mut r, Ratio { num: 0, den: 1 }, one);
    assert_eq!(crate::TEST_ERROR.get(), INVALID_PARAMETER);
    scale_region(
        &mut r,
        Ratio { num: 1, den: 65535 },
        Ratio { num: 65535, den: 1 },
    );
    // The entire negative span saturated to MIN, leaving zero width.
    assert_eq!(r.bounds, rect(0, i32::MIN, i32::MAX, i32::MAX));
    let mut single = Region::decode(&[rect(i32::MIN, -2, i32::MAX, 2)])?;
    scale_region(
        &mut single,
        Ratio { num: 1, den: 65535 },
        Ratio { num: 65535, den: 1 },
    );
    assert_eq!(single.bounds, rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX));
    Ok(())
}

#[test]
fn all_alias_combinations_are_safe() -> Result<(), u32> {
    let a = rect(0, 1, 4, 4);
    let b = rect(2, 2, 7, 7);
    for (op, func) in [
        (
            Op::Or,
            union_region
                as unsafe extern "C" fn(*mut Region, *const Region, *const Region) -> *mut Region,
        ),
        (Op::And, intersect_region),
        (Op::Diff, subtract_region),
        (Op::Xor, xor_region),
    ] {
        let expected = Region::decode(&[a])?.combine(&Region::decode(&[b])?, op)?;
        for slot in 0..3 {
            let mut first = Region::decode(&[a])?;
            let mut second = Region::decode(&[b])?;
            let mut separate = Region::from_slice(&[])?;
            let (x, y, z) = (&raw mut first, &raw mut second, &raw mut separate);
            let target = [x, y, z][slot];
            // SAFETY: all three pointers refer to live local regions. No other
            // Rust references remain live during the synchronous operation.
            assert_eq!(unsafe { func(target, x, y) }, target);
            assert_eq!([first, second, separate][slot], expected);
        }
        let mut same = Region::decode(&[a])?;
        let want = same.combine(&same, op)?;
        let p = &raw mut same;
        // SAFETY: the function contract permits three equal pointers.
        assert_eq!(unsafe { func(p, p, p) }, p);
        assert_eq!(same, want);
    }
    Ok(())
}

#[test]
fn randomized_sweep_matches_pixel_oracle() -> Result<(), u32> {
    let mut seed = 0x45ec9dedu32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 26) as i32 % 12 - 6
    };
    let mut sample = || -> Result<(Vec<Rect>, Region), u32> {
        let mut sources = vec![];
        let mut r = Region::from_slice(&[])?;
        for _ in 0..6 {
            let (l, t) = (random(), random());
            let q = rect(
                l,
                t,
                l + random().unsigned_abs() as i32 + 1,
                t + random().unsigned_abs() as i32 + 1,
            );
            sources.push(q);
            r = r.combine(&Region::decode(&[q])?, Op::Or)?;
        }
        Ok((sources, r))
    };
    for _ in 0..1024 {
        let (aa, a) = sample()?;
        let (bb, b) = sample()?;
        for op in [Op::And, Op::Or, Op::Diff, Op::Xor] {
            let actual = a.combine(&b, op)?;
            assert_eq!(Region::decode(&actual.rects)?, actual);
            let mut bounds = rect(100, 100, -100, -100);
            for y in -7..14 {
                for x in -7..14 {
                    let inside =
                        |q: &Rect| x >= q.left && x < q.right && y >= q.top && y < q.bottom;
                    let (m, n) = (aa.iter().any(inside), bb.iter().any(inside));
                    let want = match op {
                        Op::And => m && n,
                        Op::Or => m || n,
                        Op::Diff => m && !n,
                        Op::Xor => m != n,
                    };
                    assert_eq!(point_in_region(&actual, x, y) != 0, want);
                    assert_eq!(
                        rect_in_region(&actual, &rect(x, y, x + 1, y + 1)) != 0,
                        want
                    );
                    if want {
                        bounds = rect(
                            bounds.left.min(x),
                            bounds.top.min(y),
                            bounds.right.max(x + 1),
                            bounds.bottom.max(y + 1),
                        );
                    }
                }
            }
            assert_eq!(
                actual.bounds,
                if bounds.valid() {
                    bounds
                } else {
                    Rect::default()
                }
            );
        }
    }
    Ok(())
}
