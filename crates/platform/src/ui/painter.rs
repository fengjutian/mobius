//! Small drawing vocabulary over the immutable `FrameScene` queues.

use mobius_render::{Color, FrameScene, GlyphRun, Quad, Rect, TextFamily, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaintLayer {
    Content,
    Overlay,
}

pub(crate) struct UiPainter<'a> {
    scene: &'a mut FrameScene,
    clip: Rect,
    layer: PaintLayer,
}

impl<'a> UiPainter<'a> {
    pub(crate) fn new(scene: &'a mut FrameScene, clip: Rect, layer: PaintLayer) -> Self {
        Self { scene, clip, layer }
    }

    pub(crate) fn clipped(&mut self, clip: Rect) -> UiPainter<'_> {
        let clip = self.clip.intersection(clip).unwrap_or_default();
        UiPainter {
            scene: self.scene,
            clip,
            layer: self.layer,
        }
    }

    pub(crate) fn fill(&mut self, bounds: Rect, color: Color) {
        self.fill_rounded(bounds, color, 0.0);
    }

    pub(crate) fn fill_rounded(&mut self, bounds: Rect, color: Color, radius: f32) {
        let Some(_) = bounds.intersection(self.clip) else {
            return;
        };
        let quad = Quad {
            bounds,
            color,
            clip: self.clip,
            radius: radius
                .max(0.0)
                .min(bounds.size.width.min(bounds.size.height) * 0.5),
        };
        match self.layer {
            PaintLayer::Content => self.scene.quads.push(quad),
            PaintLayer::Overlay => self.scene.overlay_quads.push(quad),
        }
    }

    pub(crate) fn stroke(&mut self, bounds: Rect, color: Color, width: f32) {
        if !width.is_finite()
            || width <= 0.0
            || bounds.size.width <= 0.0
            || bounds.size.height <= 0.0
        {
            return;
        }
        let width = width
            .min(bounds.size.width * 0.5)
            .min(bounds.size.height * 0.5);
        for edge in [
            Rect::new(bounds.origin.x, bounds.origin.y, bounds.size.width, width),
            Rect::new(
                bounds.origin.x,
                bounds.max_y() - width,
                bounds.size.width,
                width,
            ),
            Rect::new(
                bounds.origin.x,
                bounds.origin.y + width,
                width,
                bounds.size.height - width * 2.0,
            ),
            Rect::new(
                bounds.max_x() - width,
                bounds.origin.y + width,
                width,
                bounds.size.height - width * 2.0,
            ),
        ] {
            self.fill(edge, color);
        }
    }

    pub(crate) fn text(
        &mut self,
        text: impl Into<String>,
        bounds: Rect,
        color: Color,
        font_size: f32,
        line_height: f32,
        family: TextFamily,
    ) {
        let text = text.into();
        if text.is_empty() || bounds.intersection(self.clip).is_none() {
            return;
        }
        let run = GlyphRun {
            text,
            bounds,
            clip: self.clip,
            color,
            font_size,
            line_height,
            family,
            no_wrap: false,
        };
        match self.layer {
            PaintLayer::Content => self.scene.glyph_runs.push(run),
            PaintLayer::Overlay => self.scene.overlay_glyph_runs.push(run),
        }
    }

    pub(crate) fn text_style(&mut self, text: impl Into<String>, bounds: Rect, style: TextStyle) {
        let mut painter = self.clipped(style.clip);
        painter.text(
            text,
            bounds,
            style.color,
            style.font_size,
            style.line_height,
            style.family,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painter_routes_content_and_overlay_to_separate_queues() {
        let mut scene = FrameScene::default();
        UiPainter::new(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            PaintLayer::Content,
        )
        .fill(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgb(1.0, 0.0, 0.0));
        UiPainter::new(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            PaintLayer::Overlay,
        )
        .text(
            "menu",
            Rect::new(0.0, 0.0, 20.0, 10.0),
            Color::rgb(1.0, 1.0, 1.0),
            12.0,
            16.0,
            TextFamily::SansSerif,
        );
        assert_eq!(scene.quads.len(), 1);
        assert_eq!(scene.overlay_glyph_runs.len(), 1);
    }

    #[test]
    fn nested_clip_is_intersected_and_offscreen_content_is_culled() {
        let mut scene = FrameScene::default();
        let mut painter = UiPainter::new(
            &mut scene,
            Rect::new(0.0, 0.0, 20.0, 20.0),
            PaintLayer::Content,
        );
        let mut nested = painter.clipped(Rect::new(10.0, 10.0, 20.0, 20.0));
        nested.fill(Rect::new(12.0, 12.0, 2.0, 2.0), Color::default());
        nested.fill(Rect::new(21.0, 21.0, 2.0, 2.0), Color::default());
        assert_eq!(scene.quads.len(), 1);
        assert_eq!(scene.quads[0].clip, Rect::new(10.0, 10.0, 10.0, 10.0));
    }

    #[test]
    fn stroke_draws_four_non_overlapping_edges() {
        let mut scene = FrameScene::default();
        let mut painter = UiPainter::new(
            &mut scene,
            Rect::new(0.0, 0.0, 20.0, 20.0),
            PaintLayer::Content,
        );
        painter.stroke(Rect::new(2.0, 3.0, 10.0, 8.0), Color::default(), 1.0);
        assert_eq!(scene.quads.len(), 4);
        assert_eq!(scene.quads[2].bounds, Rect::new(2.0, 4.0, 1.0, 6.0));
    }
}
