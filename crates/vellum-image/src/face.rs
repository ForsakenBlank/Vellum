//! face aware liquify: the sliders for eyes, nose, mouth and face shape, turned into moves
//! of liquify's mesh.
//!
//! each slider is one or two soft edged moves placed by the 68 face points: growing,
//! shifting or turning an oval part of the picture, fading to nothing at its rim. the
//! moves of every slider and face add up. their strengths are picked so that even all
//! together at full they never fold the picture over itself.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::Face;

use crate::warp::Mesh;

/// how one face is reshaped, each slider from -1 to 1 and at rest at 0
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct FaceShape {
    pub eye_size: f32,
    /// further apart above 0
    pub eye_distance: f32,
    /// outer corners up above 0
    pub eye_tilt: f32,
    pub nose_width: f32,
    /// longer above 0
    pub nose_height: f32,
    pub mouth_width: f32,
    pub mouth_height: f32,
    pub smile: f32,
    pub face_width: f32,
    pub jaw: f32,
    /// longer above 0
    pub chin: f32,
    /// taller above 0
    pub forehead: f32,
}

impl FaceShape {
    /// every slider inside its range, whatever was sent
    fn sane(self) -> Self {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        Self {
            eye_size: c(self.eye_size),
            eye_distance: c(self.eye_distance),
            eye_tilt: c(self.eye_tilt),
            nose_width: c(self.nose_width),
            nose_height: c(self.nose_height),
            mouth_width: c(self.mouth_width),
            mouth_height: c(self.mouth_height),
            smile: c(self.smile),
            face_width: c(self.face_width),
            jaw: c(self.jaw),
            chin: c(self.chin),
            forehead: c(self.forehead),
        }
    }
}

type Point = [f32; 2];

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn times(a: Point, k: f32) -> Point {
    [a[0] * k, a[1] * k]
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: Point) -> f32 {
    a[0].hypot(a[1])
}

fn middle(points: &[Point]) -> Point {
    let sum = points.iter().fold([0.0, 0.0], |a, &p| add(a, p));
    times(sum, 1.0 / points.len().max(1) as f32)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// across and down the face, as a share of the distance from the centre
    Grow(f32, f32),
    /// by this much, in picture pixels
    Shift(Point),
    /// radians, clockwise on screen
    Turn(f32),
}

/// one soft edged move of an oval part of the picture
#[derive(Debug, Clone, Copy, PartialEq)]
struct Move {
    centre: Point,
    /// half the oval's size across and down the face
    radius: Point,
    change: Change,
}

/// all the moves one face's sliders ask for
#[derive(Debug, Clone, Default)]
pub struct FaceWarp {
    /// the direction from one eye to the other
    across: Point,
    /// towards the chin
    down: Point,
    moves: Vec<Move>,
}

impl FaceWarp {
    /// none when there are not 68 points, or the eyes are on top of each other
    pub fn new(face: &Face, shape: FaceShape) -> Option<Self> {
        let p: &[Point; 68] = face.points.as_slice().try_into().ok()?;
        let s = shape.sane();
        // the eye on the left of the picture first
        let eyes = [middle(&p[36..42]), middle(&p[42..48])];
        let between = sub(eyes[1], eyes[0]);
        let iod = length(between);
        if iod.is_nan() || iod < 1.0 {
            return None;
        }
        let across = times(between, 1.0 / iod);
        let down = [-across[1], across[0]];
        let face_w = length(sub(p[16], p[0])).max(iod);
        let brows = middle(&p[17..27]);
        let face_h = dot(sub(p[8], brows), down).abs().max(iod);

        let mut warp = Self {
            across,
            down,
            moves: Vec::new(),
        };
        let mut put = |amount: f32, centre: Point, radius: Point, change: Change| {
            if amount != 0.0 {
                warp.moves.push(Move {
                    centre,
                    radius: [radius[0].max(1.0), radius[1].max(1.0)],
                    change,
                });
            }
        };

        for (side, centre, corners) in [(-1.0, eyes[0], (36, 39)), (1.0, eyes[1], (42, 45))] {
            let w = length(sub(p[corners.1], p[corners.0])).max(iod * 0.25);
            let size = 0.3 * s.eye_size;
            put(
                s.eye_size,
                centre,
                [w * 1.5, w * 1.3],
                Change::Grow(size, size),
            );
            put(
                s.eye_distance,
                centre,
                [w * 1.6, w * 1.4],
                Change::Shift(times(across, side * s.eye_distance * iod * 0.08)),
            );
            // turning the two eyes opposite ways lifts both outer corners
            put(
                s.eye_tilt,
                centre,
                [w * 1.5, w * 1.3],
                Change::Turn(-side * s.eye_tilt * 0.18),
            );
        }

        let nose_w = length(sub(p[35], p[31])).max(iod * 0.3);
        let nose_h = length(sub(p[33], p[27])).max(iod * 0.4);
        put(
            s.nose_width,
            middle(&p[31..36]),
            [nose_w * 1.3, nose_h * 0.7],
            Change::Grow(0.3 * s.nose_width, 0.0),
        );
        put(
            s.nose_height,
            p[30],
            [nose_w * 1.5, nose_h * 0.8],
            Change::Shift(times(down, s.nose_height * nose_h * 0.14)),
        );

        let mouth = middle(&p[48..68]);
        let mouth_w = length(sub(p[54], p[48])).max(iod * 0.4);
        let mouth_h = length(sub(p[57], p[51])).max(mouth_w * 0.3);
        put(
            s.mouth_width,
            mouth,
            [mouth_w, mouth_w * 0.7],
            Change::Grow(0.25 * s.mouth_width, 0.0),
        );
        put(
            s.mouth_height,
            mouth,
            [mouth_w * 0.8, mouth_h * 1.5],
            Change::Grow(0.0, 0.35 * s.mouth_height),
        );
        for corner in [p[48], p[54]] {
            put(
                s.smile,
                corner,
                [mouth_w * 0.45, mouth_w * 0.45],
                Change::Shift(times(down, -s.smile * mouth_w * 0.1)),
            );
        }

        let centre = middle(p);
        put(
            s.face_width,
            centre,
            [face_w * 0.9, face_h * 1.1],
            Change::Grow(0.2 * s.face_width, 0.0),
        );
        for (side, points) in [(-1.0, 3..6), (1.0, 11..14)] {
            put(
                s.jaw,
                middle(&p[points]),
                [face_w * 0.32, face_w * 0.32],
                Change::Shift(times(across, side * s.jaw * face_w * 0.06)),
            );
        }
        put(
            s.chin,
            p[8],
            [face_w * 0.4, face_w * 0.35],
            Change::Shift(times(down, s.chin * face_h * 0.07)),
        );
        put(
            s.forehead,
            sub(brows, times(down, face_h * 0.3)),
            [face_w * 0.7, face_h * 0.4],
            Change::Shift(times(down, -s.forehead * face_h * 0.08)),
        );
        Some(warp)
    }

    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// how far the pixel at `at` moves
    pub fn offset(&self, at: Point) -> Point {
        let mut out = [0.0, 0.0];
        for m in &self.moves {
            let from = sub(at, m.centre);
            let (u, v) = (dot(from, self.across), dot(from, self.down));
            let d2 = (u / m.radius[0]).powi(2) + (v / m.radius[1]).powi(2);
            if d2 >= 1.0 {
                continue;
            }
            // flat at the centre and at the rim, so nothing has a crease
            let w = (1.0 - d2).powi(2);
            let moved = match m.change {
                Change::Grow(x, y) => add(times(self.across, u * x), times(self.down, v * y)),
                Change::Shift(by) => by,
                Change::Turn(angle) => {
                    let (sin, cos) = angle.sin_cos();
                    sub(
                        [from[0] * cos - from[1] * sin, from[0] * sin + from[1] * cos],
                        from,
                    )
                }
            };
            out = add(out, times(moved, w));
        }
        out
    }
}

/// the warps of every face with a slider moved. shapes go with faces by their place in
/// the list.
pub fn warps(faces: &[Face], shapes: &[FaceShape]) -> Vec<FaceWarp> {
    faces
        .iter()
        .zip(shapes)
        .filter_map(|(f, &s)| FaceWarp::new(f, s))
        .filter(|w| !w.is_empty())
        .collect()
}

/// how far each of the mesh's points moves for the faces, none when nothing does
pub fn offsets(mesh: &Mesh, warps: &[FaceWarp]) -> Vec<Point> {
    if warps.is_empty() {
        return Vec::new();
    }
    (0..mesh.points.len())
        .map(|i| {
            let home = mesh.home(i);
            warps.iter().fold([0.0, 0.0], |a, w| add(a, w.offset(home)))
        })
        .collect()
}

/// the mesh as the brushes left it, with the face sliders on top. what the freeze mask
/// covers stays put.
pub fn with_offsets(mesh: &Mesh, offsets: &[Point]) -> Mesh {
    let mut out = mesh.clone();
    for (i, (p, o)) in out.points.iter_mut().zip(offsets).enumerate() {
        let free = 1.0 - mesh.frozen.get(i).copied().unwrap_or(0.0);
        *p = add(*p, times(*o, free));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use vellum_gpu::IRect;

    use super::*;

    /// a front on face about 200 wide, its eyes 90 apart, centred on (200, 200)
    pub(crate) fn face() -> Face {
        let mut p: Vec<Point> = Vec::with_capacity(68);
        // jaw: from ear to ear round the chin
        p.extend((0..17).map(|i| {
            let a = std::f32::consts::PI * (1.0 - i as f32 / 16.0);
            [200.0 + 100.0 * a.cos(), 180.0 + 130.0 * a.sin()]
        }));
        // brows, then the nose bridge and nostrils
        p.extend((0..5).map(|i| [125.0 + 12.0 * i as f32, 150.0]));
        p.extend((0..5).map(|i| [227.0 + 12.0 * i as f32, 150.0]));
        p.extend((0..4).map(|i| [200.0, 175.0 + 13.0 * i as f32]));
        p.extend((0..5).map(|i| [176.0 + 12.0 * i as f32, 228.0]));
        for cx in [155.0, 245.0] {
            p.extend(
                [
                    [-20.0, 0.0],
                    [-10.0, -7.0],
                    [10.0, -7.0],
                    [20.0, 0.0],
                    [10.0, 7.0],
                    [-10.0, 7.0],
                ]
                .map(|[x, y]: Point| [cx + x, 175.0 + y]),
            );
        }
        // outer lips from the left corner over the top and back, then inner
        for (n, w, h) in [(12, 36.0, 16.0), (8, 26.0, 8.0)] {
            p.extend((0..n).map(|i| {
                let a = std::f32::consts::TAU * i as f32 / n as f32 + std::f32::consts::PI;
                [200.0 + w * a.cos(), 262.0 + h * a.sin()]
            }));
        }
        Face {
            rect: [100.0, 120.0, 200.0, 190.0],
            score: 0.9,
            points: p,
        }
    }

    fn warp(shape: FaceShape) -> FaceWarp {
        FaceWarp::new(&face(), shape).unwrap()
    }

    fn moved(w: &FaceWarp, p: Point) -> Point {
        add(p, w.offset(p))
    }

    /// how far apart two points end up
    fn apart(w: &FaceWarp, a: Point, b: Point) -> f32 {
        length(sub(moved(w, b), moved(w, a)))
    }

    #[test]
    fn a_face_at_rest_moves_nothing() {
        let w = warp(FaceShape::default());
        assert!(w.is_empty());
        assert!(warps(&[face()], &[FaceShape::default()]).is_empty());
    }

    #[test]
    fn eye_sliders_change_the_eyes_and_leave_the_mouth() {
        let p = face().points;
        let big = warp(FaceShape {
            eye_size: 1.0,
            ..Default::default()
        });
        assert!(apart(&big, p[36], p[39]) > 45.0, "from 40 wide");
        assert!(apart(&big, p[42], p[45]) > 45.0);
        assert_eq!(big.offset(p[48]), [0.0, 0.0]);
        let small = warp(FaceShape {
            eye_size: -1.0,
            ..Default::default()
        });
        assert!(apart(&small, p[36], p[39]) < 35.0);

        let wide = warp(FaceShape {
            eye_distance: 1.0,
            ..Default::default()
        });
        assert!(moved(&wide, [155.0, 175.0])[0] < 150.0);
        assert!(moved(&wide, [245.0, 175.0])[0] > 250.0);

        let tilted = warp(FaceShape {
            eye_tilt: 1.0,
            ..Default::default()
        });
        // outer corners up, inner corners down
        assert!(moved(&tilted, p[36])[1] < p[36][1] && moved(&tilted, p[45])[1] < p[45][1]);
        assert!(moved(&tilted, p[39])[1] > p[39][1] && moved(&tilted, p[42])[1] > p[42][1]);
    }

    #[test]
    fn nose_mouth_and_face_sliders_go_the_way_they_say() {
        let p = face().points;
        let one = |f: fn(&mut FaceShape)| {
            let mut s = FaceShape::default();
            f(&mut s);
            warp(s)
        };
        assert!(
            apart(&one(|s| s.nose_width = -1.0), p[31], p[35]) < 42.0,
            "from 48"
        );
        assert!(moved(&one(|s| s.nose_height = 1.0), p[30])[1] > p[30][1] + 4.0);
        assert!(
            apart(&one(|s| s.mouth_width = 1.0), p[48], p[54]) > 76.0,
            "from 72"
        );
        assert!(
            apart(&one(|s| s.mouth_height = 1.0), p[51], p[57]) > 36.0,
            "from 32"
        );
        let smile = one(|s| s.smile = 1.0);
        assert!(moved(&smile, p[48])[1] < p[48][1] - 5.0);
        assert!(moved(&smile, p[54])[1] < p[54][1] - 5.0);
        assert!(
            apart(&one(|s| s.face_width = -1.0), p[2], p[14])
                < apart(&warp(FaceShape::default()), p[2], p[14]) - 8.0
        );
        assert!(
            apart(&one(|s| s.jaw = 1.0), p[4], p[12])
                > apart(&warp(FaceShape::default()), p[4], p[12]) + 10.0
        );
        assert!(moved(&one(|s| s.chin = 1.0), p[8])[1] > p[8][1] + 7.0);
        assert!(moved(&one(|s| s.forehead = 1.0), [200.0, 110.0])[1] < 105.0);
    }

    #[test]
    fn a_tilted_face_is_shaped_along_its_own_axes() {
        let (sin, cos) = 0.5f32.sin_cos();
        let turn = |p: Point| {
            let d = sub(p, [200.0, 200.0]);
            add(
                [200.0, 200.0],
                [d[0] * cos - d[1] * sin, d[0] * sin + d[1] * cos],
            )
        };
        let mut turned = face();
        turned.points = turned.points.iter().map(|&p| turn(p)).collect();
        let shape = FaceShape {
            eye_size: 0.4,
            nose_width: 0.8,
            smile: 1.0,
            chin: -0.6,
            ..Default::default()
        };
        let (straight, leaning) = (warp(shape), FaceWarp::new(&turned, shape).unwrap());
        for p in [
            [150.0, 172.0],
            [190.0, 226.0],
            [165.0, 262.0],
            [200.0, 305.0],
        ] {
            let want = turn(moved(&straight, p));
            let got = moved(&leaning, turn(p));
            assert!(length(sub(want, got)) < 0.01, "{want:?} {got:?}");
        }
    }

    #[test]
    fn every_slider_at_full_together_never_folds_the_picture() {
        for sign in [-1.0, 1.0] {
            // and the two mixtures most likely to push into each other
            for flip in [1.0, -1.0] {
                let (a, b) = (sign, sign * flip);
                let w = warp(FaceShape {
                    eye_size: a,
                    eye_distance: b,
                    eye_tilt: a,
                    nose_width: b,
                    nose_height: a,
                    mouth_width: b,
                    mouth_height: a,
                    smile: b,
                    face_width: a,
                    jaw: b,
                    chin: a,
                    forehead: b,
                });
                for y in 0..400 {
                    for x in 0..400 {
                        let p = [x as f32, y as f32];
                        let right = sub(moved(&w, [p[0] + 1.0, p[1]]), moved(&w, p));
                        let below = sub(moved(&w, [p[0], p[1] + 1.0]), moved(&w, p));
                        let turn = right[0] * below[1] - right[1] * below[0];
                        assert!(turn > 0.05, "folds at {p:?} with {a} and {b}: {turn}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_mesh_takes_the_sliders_on_top_of_the_brushes_except_where_frozen() {
        let mut mesh = Mesh::identity(IRect::of_size(400, 400), 8.0);
        let warps = warps(
            &[face()],
            &[FaceShape {
                chin: 1.0,
                ..Default::default()
            }],
        );
        let moves = offsets(&mesh, &warps);
        let chin = (0..mesh.points.len())
            .find(|&i| mesh.home(i) == [200.0, 312.0])
            .unwrap();
        mesh.points[chin][0] += 3.0;
        let out = with_offsets(&mesh, &moves);
        assert_eq!(out.points[chin][0], 203.0);
        assert!(out.points[chin][1] > 315.0);
        assert_eq!(out.points[0], mesh.points[0]);

        mesh.frozen = vec![1.0; mesh.points.len()];
        assert_eq!(with_offsets(&mesh, &moves).points, mesh.points);
        assert!(offsets(&mesh, &[]).is_empty());
        assert!(with_offsets(&mesh, &[]).points == mesh.points);
    }

    #[test]
    fn points_that_are_not_a_face_are_left_alone() {
        let mut odd = face();
        odd.points.truncate(10);
        let shape = FaceShape {
            chin: 1.0,
            ..Default::default()
        };
        assert!(FaceWarp::new(&odd, shape).is_none());
        odd.points = vec![[5.0, 5.0]; 68];
        assert!(FaceWarp::new(&odd, shape).is_none());
    }
}
