//! Playfield to window mapping.

/// Playfield size in osu! pixels.
pub const PLAYFIELD_SIZE: [f32; 2] = [512.0, 384.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub scale: f32,
    pub offset: [f32; 2],
}

impl Layout {
    /// lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfieldAdjustmentContainer.cs OsuPlayfieldAdjustmentContainer
    /// (ctor and ScalingContainer.Update). The container takes 0.8 of the window in both axes, fits a 4:3
    /// area inside it, centres it, and scales 512 playfield pixels to the width of that area.
    pub fn for_window(width: f32, height: f32) -> Self {
        const PLAYFIELD_SIZE_ADJUST: f32 = 0.8;
        let area_w = (width * PLAYFIELD_SIZE_ADJUST).min(height * PLAYFIELD_SIZE_ADJUST * (4.0 / 3.0));
        let scale = area_w / PLAYFIELD_SIZE[0];
        // lazer: OsuPlayfieldAdjustmentContainer ScalingContainer.Update: gameplay always sets AlignWithStoryboard
        // (DrawableOsuRuleset.CreatePlayfieldAdjustmentContainer), which moves the playfield down 8 osu! px.
        let offset = [
            width / 2.0 - PLAYFIELD_SIZE[0] * scale / 2.0,
            height / 2.0 - PLAYFIELD_SIZE[1] * scale / 2.0 + 8.0 * scale,
        ];
        Self { scale, offset }
    }

    pub fn to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        [self.offset[0] + p[0] * self.scale, self.offset[1] + p[1] * self.scale]
    }

    pub fn to_playfield(&self, p: [f32; 2]) -> [f32; 2] {
        [(p[0] - self.offset[0]) / self.scale, (p[1] - self.offset[1]) / self.scale]
    }
}
