#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Front,
    Back,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub key: &'static str,
    pub facing: Facing,
    pub step: Step,
    pub svg: &'static str,
}

pub fn all() -> &'static [Frame] {
    &FRAMES
}

pub fn find(facing: Facing, step: Step) -> &'static Frame {
    FRAMES
        .iter()
        .find(|frame| frame.facing == facing && frame.step == step)
        .expect("all character frames must be registered")
}

const FRAMES: [Frame; 6] = [
    Frame {
        key: "boy-front-left",
        facing: Facing::Front,
        step: Step::Left,
        svg: FRONT_LEFT,
    },
    Frame {
        key: "boy-front-right",
        facing: Facing::Front,
        step: Step::Right,
        svg: FRONT_RIGHT,
    },
    Frame {
        key: "boy-back-left",
        facing: Facing::Back,
        step: Step::Left,
        svg: BACK_LEFT,
    },
    Frame {
        key: "boy-back-right",
        facing: Facing::Back,
        step: Step::Right,
        svg: BACK_RIGHT,
    },
    Frame {
        key: "boy-side-left",
        facing: Facing::Side,
        step: Step::Left,
        svg: SIDE_LEFT,
    },
    Frame {
        key: "boy-side-right",
        facing: Facing::Side,
        step: Step::Right,
        svg: SIDE_RIGHT,
    },
];

const FRONT_LEFT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M22 35 C23 16 36 7 51 8 C69 8 79 23 78 36 C70 30 63 30 57 23 C48 32 35 35 22 35 Z"/>
<path d="M50 10 C31 10 22 24 22 40 C22 55 34 65 50 65 C66 65 78 54 78 40 C78 24 69 10 50 10 Z M50 18 C64 18 70 28 70 40 C70 49 62 57 50 57 C38 57 30 49 30 40 C30 28 36 18 50 18 Z"/>
<path d="M36 36 L42 36 L42 42 L36 42 Z M58 36 L64 36 L64 42 L58 42 Z M43 51 Q50 55 57 51 L57 47 Q50 51 43 47 Z"/>
<path d="M32 60 L68 60 L75 91 L25 91 Z M39 67 L33 84 L67 84 L61 67 Z"/>
<path d="M32 63 L17 70 L12 83 L22 87 L37 71 Z M29 69 L20 80 L22 81 L32 73 Z"/>
<path d="M68 63 L82 77 L87 72 L95 78 L82 88 Z M72 68 L82 82 L84 78 L74 70 Z"/>
<path d="M31 87 L45 87 L43 106 L20 111 L18 105 Z M34 93 L39 102 L28 105 L24 102 Z M55 87 L69 87 L79 106 L75 112 L55 103 Z M60 93 L59 101 L69 105 L66 101 Z"/>
</svg>"#
);

const FRONT_RIGHT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M22 35 C23 16 36 7 51 8 C69 8 79 23 78 36 C70 30 63 30 57 23 C48 32 35 35 22 35 Z"/>
<path d="M50 10 C31 10 22 24 22 40 C22 55 34 65 50 65 C66 65 78 54 78 40 C78 24 69 10 50 10 Z M50 18 C64 18 70 28 70 40 C70 49 62 57 50 57 C38 57 30 49 30 40 C30 28 36 18 50 18 Z"/>
<path d="M36 36 L42 36 L42 42 L36 42 Z M58 36 L64 36 L64 42 L58 42 Z M43 51 Q50 55 57 51 L57 47 Q50 51 43 47 Z"/>
<path d="M32 60 L68 60 L75 91 L25 91 Z M39 67 L33 84 L67 84 L61 67 Z"/>
<path d="M32 63 L18 77 L13 72 L5 78 L18 88 Z M28 68 L18 82 L16 78 L26 70 Z"/>
<path d="M68 63 L83 70 L88 83 L78 87 L63 71 Z M71 69 L80 80 L78 81 L68 73 Z"/>
<path d="M31 87 L45 87 L45 103 L25 112 L21 106 Z M35 93 L34 101 L28 105 L25 102 Z M55 87 L69 87 L82 105 L80 111 L57 106 Z M61 93 L66 102 L73 105 L71 101 Z"/>
</svg>"#
);

const BACK_LEFT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M21 36 C20 17 34 7 51 7 C70 7 82 22 78 38 C70 31 61 29 54 23 C46 33 33 37 21 36 Z"/>
<path d="M50 10 C31 10 22 24 22 40 C22 55 34 65 50 65 C66 65 78 54 78 40 C78 24 69 10 50 10 Z M50 18 C64 18 70 28 70 40 C70 49 62 57 50 57 C38 57 30 49 30 40 C30 28 36 18 50 18 Z"/>
<path d="M42 55 L58 55 L60 61 L40 61 Z M31 20 C38 11 62 11 69 20 L68 26 C60 18 40 18 32 26 Z M47 12 L53 12 L53 18 L47 18 Z"/>
<path d="M32 60 L68 60 L75 91 L25 91 Z M39 67 L33 84 L67 84 L61 67 Z"/>
<path d="M32 63 L17 70 L12 83 L22 87 L37 71 Z M29 69 L20 80 L22 81 L32 73 Z"/>
<path d="M68 63 L82 77 L87 72 L95 78 L82 88 Z M72 68 L82 82 L84 78 L74 70 Z"/>
<path d="M31 87 L45 87 L43 106 L20 111 L18 105 Z M34 93 L39 102 L28 105 L24 102 Z M55 87 L69 87 L79 106 L75 112 L55 103 Z M60 93 L59 101 L69 105 L66 101 Z"/>
</svg>"#
);

const BACK_RIGHT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M21 36 C20 17 34 7 51 7 C70 7 82 22 78 38 C70 31 61 29 54 23 C46 33 33 37 21 36 Z"/>
<path d="M50 10 C31 10 22 24 22 40 C22 55 34 65 50 65 C66 65 78 54 78 40 C78 24 69 10 50 10 Z M50 18 C64 18 70 28 70 40 C70 49 62 57 50 57 C38 57 30 49 30 40 C30 28 36 18 50 18 Z"/>
<path d="M42 55 L58 55 L60 61 L40 61 Z M31 20 C38 11 62 11 69 20 L68 26 C60 18 40 18 32 26 Z M47 12 L53 12 L53 18 L47 18 Z"/>
<path d="M32 60 L68 60 L75 91 L25 91 Z M39 67 L33 84 L67 84 L61 67 Z"/>
<path d="M32 63 L18 77 L13 72 L5 78 L18 88 Z M28 68 L18 82 L16 78 L26 70 Z"/>
<path d="M68 63 L83 70 L88 83 L78 87 L63 71 Z M71 69 L80 80 L78 81 L68 73 Z"/>
<path d="M31 87 L45 87 L45 103 L25 112 L21 106 Z M35 93 L34 101 L28 105 L25 102 Z M55 87 L69 87 L82 105 L80 111 L57 106 Z M61 93 L66 102 L73 105 L71 101 Z"/>
</svg>"#
);

const SIDE_LEFT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M21 36 C20 17 34 7 50 8 C67 8 77 19 78 32 L88 38 L78 43 C70 34 58 31 50 24 C42 33 31 37 21 36 Z"/>
<path d="M47 10 C28 11 21 24 22 40 C23 55 34 65 50 64 L72 55 L85 43 L72 38 C75 21 64 9 47 10 Z M48 18 C59 17 67 26 64 38 L76 43 L67 49 L48 56 C38 57 30 49 30 40 C29 28 35 19 48 18 Z"/>
<path d="M57 34 L64 34 L64 40 L57 40 Z M68 47 L75 47 L74 51 L67 51 Z M30 38 C22 35 18 39 21 45 C24 49 29 49 34 45 Z"/>
<path d="M34 60 L65 60 L71 91 L28 91 Z M41 67 L36 84 L62 84 L58 67 Z"/>
<path d="M34 64 L18 69 L12 83 L22 87 L39 72 Z M31 70 L20 80 L22 81 L34 74 Z"/>
<path d="M63 63 L78 75 L88 69 L95 76 L78 87 Z M68 69 L80 80 L83 76 L70 71 Z"/>
<path d="M31 87 L45 87 L42 106 L20 111 L18 105 Z M34 93 L38 102 L28 105 L24 102 Z M55 87 L69 87 L81 106 L77 112 L57 104 Z M60 93 L60 102 L70 105 L66 100 Z"/>
</svg>"#
);

const SIDE_RIGHT: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="116" viewBox="0 0 100 116">"#,
    r#"
<path d="M21 36 C20 17 34 7 50 8 C67 8 77 19 78 32 L88 38 L78 43 C70 34 58 31 50 24 C42 33 31 37 21 36 Z"/>
<path d="M47 10 C28 11 21 24 22 40 C23 55 34 65 50 64 L72 55 L85 43 L72 38 C75 21 64 9 47 10 Z M48 18 C59 17 67 26 64 38 L76 43 L67 49 L48 56 C38 57 30 49 30 40 C29 28 35 19 48 18 Z"/>
<path d="M57 34 L64 34 L64 40 L57 40 Z M68 47 L75 47 L74 51 L67 51 Z M30 38 C22 35 18 39 21 45 C24 49 29 49 34 45 Z"/>
<path d="M34 60 L65 60 L71 91 L28 91 Z M41 67 L36 84 L62 84 L58 67 Z"/>
<path d="M34 64 L20 76 L13 71 L6 78 L19 87 Z M30 70 L18 81 L15 77 L28 71 Z"/>
<path d="M63 63 L82 69 L88 82 L78 87 L58 72 Z M68 69 L80 81 L78 82 L65 74 Z"/>
<path d="M31 87 L45 87 L45 103 L25 112 L21 106 Z M35 93 L34 101 L28 105 L25 102 Z M55 87 L69 87 L82 105 L80 111 L57 106 Z M61 93 L66 102 L73 105 L71 101 Z"/>
</svg>"#
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pose_is_valid_svg() {
        for frame in all() {
            font_rasterizer::svg::svg_to_vector_vertex(frame.svg)
                .unwrap_or_else(|_| panic!("invalid SVG frame: {}", frame.key));
        }
    }
}
