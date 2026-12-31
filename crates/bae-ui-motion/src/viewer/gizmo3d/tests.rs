use super::*;

fn seen_from(position: [f64; 3]) -> (Gizmo, View) {
    let (size, middle) = (DVec2::new(400.0, 300.0), DVec3::new(200.0, 150.0, 0.0));
    let eye = DVec3::from_array(position);
    let (none, zoom) = (DVec3::ZERO, 400.0 * 50.0 / 36.0);
    let world = DMat4::IDENTITY;
    let camera = Camera::from_transform(world, eye, Some(middle), none, none, zoom);
    let view = View {
        origin: Pos2::ZERO,
        scale: 1.0,
        aspect: 1.0,
        point: 6.0,
        camera: Some((camera, size)),
    };
    let points = screen_size(&view);
    let gizmo = Gizmo {
        origin: middle,
        axes: [DVec3::X, DVec3::Y, DVec3::Z],
        length: f64::from(points),
        k: points / SIZE,
        toward: (eye - middle).normalize(),
        scalable: true,
    };
    (gizmo, view)
}

const TURNED: [f64; 3] = [-61.026, -40.011, -452.11];
const FRONT: [f64; 3] = [200.0, 150.0, -555.556];

/// AE 26.2.1: press at each offset from the centre of a 400 × 300 comp at
/// 100% and drag (9, 7). The camera faces the solid or orbits 30° and 20°.
/// s: X scale. X, Y, Z: turns about it. x, y, z: moves along it. `.`: none of these.
#[test]
fn a_press_takes_the_part_it_takes_in_after_effects() {
    let turned = "2,-40y 5,-41y 6,-43X 8,-44X 12,-47X 15,-50Z 17,-52Z 19,-53Z 21,-55Z 23,-57Z 11,-24X 14,-25X \
        16,-26X 18,-27X 22,-29X 27,-31X 29,-32X 31,-32X 33,-34Z 36,-35Z 18,-3x 21,-3x 23,-4x 25,-4x \
        30,-5x 35,-6x 37,-6x 39,-7x 41,-7x 44,-8s 43,2. 45,5Y 46,7Y 46,9Y 49,13Y 51,17Y \
        52,19. 53,21. 54,24. 56,26. 47,0Y 49,1Y 51,2Y 53,3Y 58,5Y 62,7Y 64,8Y 66,9Y \
        68,11. 71,12. 47,4Y 49,2Y 51,1Y 53,0Y 57,-3Y 61,-6x 62,-7x 64,-8x 67,-10x 69,-11x \
        34,-25. 37,-26Z 39,-26Z 40,-27Z 45,-29Z 50,-30Z 52,-31. 54,-32. 57,-33. 59,-34. 27,-37Z 29,-39Z \
        30,-40Z 32,-42Z 35,-45Z 39,-49Z 40,-50Z 42,-51Z 44,-54. 46,-56. 15,-44X 16,-47X 17,-48Z 18,-50Z \
        19,-55Z 21,-60Z 21,-62. 22,-64. 23,-67. 24,-69. -9,-92. -2,-92. 5,-92. 12,-92. 19,-92. 26,-92. \
        33,-92. 40,-92. 47,-92. 54,-92. 61,-92. 68,-92. 75,-92. -9,-85. -2,-85y 5,-85y 12,-85. 19,-85. \
        26,-85. 33,-85. 40,-85. 47,-85. 54,-85. 61,-85. 68,-85. 75,-85. -9,-78y -2,-78y 5,-78y 12,-78. \
        19,-78. 26,-78. 33,-78. 40,-78. 47,-78. 54,-78. 61,-78. 68,-78. 75,-78. -9,-71y -2,-71y 5,-71y \
        12,-71. 19,-71. 26,-71. 33,-71. 40,-71. 47,-71. 54,-71. 61,-71. 68,-71. 75,-71. -9,-64. -2,-64y \
        5,-64y 12,-64. 19,-64. 26,-64. 33,-64. 40,-64. 47,-64.";
    let front = "0,-56X 56,0Y 0,-12X 0,-18X 0,-24X 0,-30X 0,-36X 0,-42X 0,-48X 0,-52X 4,-42X 7,-42X 9,-42X 11,-42X \
        13,-42. 12,0Y 18,0Y 24,0Y 30,0Y 36,0Y 42,0Y 48,0Y 52,0Y 42,4Y 42,7Y 42,9Y \
        42,11Y";
    for (from, presses) in [(TURNED, turned), (FRONT, front)] {
        let (gizmo, view) = seen_from(from);
        for press in presses.split_whitespace() {
            let (at, expected) = press.split_at(press.len() - 1);
            let (x, y) = at.split_once(',').unwrap();
            let at = Pos2::new(200.0, 150.0) + vec2(x.parse().unwrap(), y.parse().unwrap());
            let part = match gizmo.hit(&view, at, Style::Universal) {
                Some(Part::Ring(i)) => ["X", "Y", "Z"][i],
                Some(Part::Arrow(i)) => ["x", "y", "z"][i],
                Some(Part::Square(0)) => "s",
                None => ".",
                other => panic!("{press}: {other:?}"),
            };
            assert_eq!(part, expected, "{press} from {from:?}");
        }
    }
}

#[test]
fn a_turn_is_as_far_as_in_after_effects() {
    let turned = [
        (0, [6.0, -43.0], 18.5),
        (0, [11.0, -24.0], 18.4),
        (0, [22.0, -29.0], 10.8),
        (0, [31.0, -32.0], 7.9),
        (1, [46.0, 9.0], 10.6),
        (1, [49.0, 1.0], 18.5),
        (1, [51.0, 17.0], 5.2),
        (1, [62.0, 7.0], 11.7),
        (2, [17.0, -52.0], 14.5),
        (2, [33.0, -34.0], 15.2),
        (2, [50.0, -30.0], 10.3),
        (2, [42.0, -51.0], 11.6),
    ];
    // Edge-on, wherever it was taken: along the line, a round in 300 points at full size.
    let front = [
        (0, [0.0, -12.0], 11.3),
        (0, [0.0, -52.0], 11.3),
        (0, [11.0, -42.0], 11.3),
        (1, [12.0, 0.0], -14.5),
        (1, [52.0, 0.0], -14.5),
        (1, [42.0, 11.0], -14.5),
    ];
    for (from, turns) in [(TURNED, &turned[..]), (FRONT, &front[..])] {
        let (gizmo, view) = seen_from(from);
        for (axis, press, expected) in turns {
            let at = DVec2::new(200.0, 150.0) + DVec2::from_array(*press);
            let turn = Turn::of(&gizmo, &view, *axis).unwrap();
            let now = turn.degrees(at, at + DVec2::new(9.0, 7.0), 0.0).unwrap();
            assert!(
                (now - expected).abs() < 0.11,
                "{axis} {press:?}: {now} {expected}"
            );
        }
    }
}

/// The arrows' length by the height of the comp on screen.
#[test]
fn the_gizmo_is_as_large_as_in_after_effects() {
    for (height, scale, points) in [
        (300.0, 1.0, 85.0),
        (600.0, 0.5, 85.0),
        (300.0, 2.0, 115.0),
        (1080.0, 0.5, 115.0),
        (1080.0, 1.0, 115.0),
        (1080.0, 0.25, 81.0),
        (150.0, 1.0, 61.0),
    ] {
        let (_, view) = seen_from(FRONT);
        let camera = view.camera.map(|(c, _)| (c, DVec2::new(400.0, height)));
        let now = screen_size(&View {
            scale,
            camera,
            ..view
        });
        assert!((now - points).abs() < 2.0, "{height} at {scale}: {now}");
    }
}
