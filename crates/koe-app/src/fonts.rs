pub const REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub const MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
pub const BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub const ITALIC: &[u8] = include_bytes!("../assets/fonts/Inter-Italic.ttf");
pub const MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf");
pub const ALL: [&[u8]; 5] = [REGULAR, MEDIUM, BOLD, ITALIC, MONO];

#[test]
fn coverage() {
    for bytes in ALL {
        let face = ttf_parser::Face::parse(bytes, 0).unwrap();
        for c in ('А'..='я').chain("ЁёІіЇїҐґЄє".chars()) {
            assert!(face.glyph_index(c).is_some(), "{c}");
        }
        if bytes != MONO {
            for c in "✓«»·—↵↻▶■↓".chars() {
                assert!(face.glyph_index(c).is_some(), "{c}");
            }
        }
    }
}
