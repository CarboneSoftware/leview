//! The size with which a picture is shown.

/// Width and height, in pixels.
pub type Size = [u32; 2];

/// Bytes of a pixel on its way to the screen: blue, green, red and alpha.
pub const PIXEL_BYTES: usize = 4;

/// The size of `picture` in a stage of real pixels: whole if it fits, otherwise reduced until it does,
/// with its proportions (FR-08).
pub fn fitted(picture: Size, stage: Size) -> Size {
    if picture[0] <= stage[0].max(1) && picture[1] <= stage[1].max(1) {
        return picture;
    }
    filling(picture, stage)
}

/// The largest size with the proportions of `picture` that fits in a stage, also if it is larger than the picture.
pub fn filling(picture: Size, stage: Size) -> Size {
    let [width, height] = picture.map(|side| u64::from(side.max(1)));
    let [stage_width, stage_height] = stage.map(|side| u64::from(side.max(1)));
    // A side that is not the limit is rounded, and never disappears.
    let reduce = |side: u64, by: u64, from: u64| ((side * by + from / 2) / from).max(1) as u32;
    if width * stage_height >= height * stage_width {
        [stage_width as u32, reduce(height, stage_width, width)]
    } else {
        [reduce(width, stage_height, height), stage_height as u32]
    }
}

/// Bytes of a picture of this size, without space between its rows.
pub fn byte_length([width, height]: Size) -> usize {
    width as usize * height as usize * PIXEL_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_picture_keeps_its_size() {
        assert_eq!(fitted([640, 480], [1280, 756]), [640, 480]);
        assert_eq!(fitted([1280, 756], [1280, 756]), [1280, 756]);
    }

    #[test]
    fn a_large_one_is_reduced_with_its_proportions() {
        assert_eq!(fitted([4000, 3000], [1280, 756]), [1008, 756]);
        assert_eq!(fitted([3000, 4000], [1280, 756]), [567, 756]);
        assert_eq!(fitted([4000, 500], [1280, 756]), [1280, 160]);
    }

    #[test]
    fn a_small_one_can_fill_the_stage() {
        assert_eq!(filling([64, 36], [336, 189]), [336, 189]);
        assert_eq!(filling([360, 640], [336, 189]), [106, 189]);
        assert_eq!(filling([4000, 3000], [1280, 756]), [1008, 756]);
        assert_eq!(filling([0, 0], [0, 7]), [1, 1]);
    }

    #[test]
    fn it_never_leaves_the_stage_nor_disappears() {
        assert_eq!(fitted([65_535, 1], [1280, 756]), [1280, 1]);
        assert_eq!(fitted([1, 65_535], [1280, 756]), [1, 756]);
        assert_eq!(fitted([100, 100], [0, 0]), [1, 1]);
        for width in (1..5000).step_by(37) {
            for stage in [[1, 1], [7, 900], [1280, 756]] {
                let [w, h] = fitted([width, 3001], stage);
                assert!(w >= 1 && h >= 1 && w <= stage[0] && h <= stage[1]);
            }
        }
    }
}
