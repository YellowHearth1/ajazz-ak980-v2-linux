//! Ubuntu, bundled so the app looks the same everywhere (Ubuntu Font Licence, data/fonts).

use iced::Font;
use iced::font::Weight;

pub const REGULAR: Font = Font::with_name("Ubuntu");
pub const MEDIUM: Font = Font { weight: Weight::Medium, ..REGULAR };
pub const BOLD: Font = Font { weight: Weight::Bold, ..REGULAR };
pub const MONO: Font = Font::with_name("Ubuntu Mono");

pub const FILES: [&[u8]; 4] = [
    include_bytes!("../../../data/fonts/Ubuntu-R.ttf"),
    include_bytes!("../../../data/fonts/Ubuntu-M.ttf"),
    include_bytes!("../../../data/fonts/Ubuntu-B.ttf"),
    include_bytes!("../../../data/fonts/UbuntuMono-R.ttf"),
];
