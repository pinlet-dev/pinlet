use crate::painter::Color;

pub mod spacing {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

pub mod radius {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
}

/// Theme tokens for platform-independent drawing. Metrics are expressed in DIPs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Theme {
    pub surface: Color,
    pub text: Color,
    pub secondary_text: Color,
    pub border: Color,
    pub spacing: f32,
    pub corner_radius: f32,
    pub control: Color,
    pub hover: Color,
    pub pressed: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub success: Color,
    pub danger: Color,
}

impl Theme {
    pub const fn light() -> Self {
        Self {
            surface: Color::from_rgb8(0xf3, 0xf3, 0xf3),
            text: Color::from_rgb8(0x20, 0x21, 0x24),
            secondary_text: Color::from_rgb8(0x5f, 0x63, 0x68),
            border: Color::from_rgb8(0xd2, 0xd5, 0xda),
            spacing: spacing::SM,
            corner_radius: radius::SM,
            control: Color::from_rgb8(0xff, 0xff, 0xff),
            hover: Color::from_rgb8(0xee, 0xf3, 0xfc),
            pressed: Color::from_rgb8(0xd7, 0xe5, 0xfc),
            accent: Color::from_rgb8(0x23, 0x5f, 0xbd),
            on_accent: Color::from_rgb8(0xff, 0xff, 0xff),
            success: Color::from_rgb8(0x14, 0x65, 0x3d),
            danger: Color::from_rgb8(0xa7, 0x23, 0x32),
        }
    }

    pub const fn dark() -> Self {
        Self {
            surface: Color::from_rgb8(0x20, 0x21, 0x24),
            text: Color::from_rgb8(0xf3, 0xf3, 0xf3),
            secondary_text: Color::from_rgb8(0xbd, 0xc1, 0xc6),
            border: Color::from_rgb8(0x46, 0x49, 0x50),
            spacing: spacing::SM,
            corner_radius: radius::SM,
            control: Color::from_rgb8(0x2a, 0x2c, 0x31),
            hover: Color::from_rgb8(0x33, 0x3c, 0x4c),
            pressed: Color::from_rgb8(0x3b, 0x4d, 0x68),
            accent: Color::from_rgb8(0x86, 0xb2, 0xff),
            on_accent: Color::from_rgb8(0x14, 0x24, 0x3f),
            success: Color::from_rgb8(0x79, 0xd9, 0xa4),
            danger: Color::from_rgb8(0xff, 0x9b, 0xa4),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}
