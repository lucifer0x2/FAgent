//! A painter that draws nothing and fails where a layer is inside a clip path, or where what is
//! pushed and popped does not match: [`Painter::push_clip_path`] is not for layers.
use crate::Painter;
use vello_common::blurred_rounded_rect::BlurredCorners;
use vello_common::filter_effects::Filter;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::PaintType;
use vello_common::peniko::{BlendMode, Fill};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Open {
    Layer,
    ClipPath,
}

#[derive(Default)]
pub(crate) struct Nesting(Vec<Open>);

impl Nesting {
    pub fn finish(self) {
        assert_eq!(self.0, [], "left open");
    }

    fn layer(&mut self) {
        assert!(!self.0.contains(&Open::ClipPath), "a layer in a clip path");
        self.0.push(Open::Layer);
    }
}

impl Painter for Nesting {
    fn set_transform(&mut self, _: Affine) {}
    fn set_paint(&mut self, _: PaintType) {}
    fn set_paint_transform(&mut self, _: Affine) {}
    fn reset_paint_transform(&mut self) {}
    fn set_fill_rule(&mut self, _: Fill) {}
    fn fill_path(&mut self, _: &BezPath) {}
    fn fill_rect(&mut self, _: &Rect) {}
    fn fill_blurred_rounded_rect_in(
        &mut self,
        _: &BezPath,
        _: &Rect,
        _: BlurredCorners,
        _: f32,
        _: bool,
    ) {
    }
    fn push_clip_layer(&mut self, _: &BezPath) {
        self.layer();
    }
    fn push_clip_path(&mut self, _: &BezPath) {
        self.0.push(Open::ClipPath);
    }
    fn pop_clip(&mut self) {
        assert_eq!(self.0.pop(), Some(Open::ClipPath));
    }
    fn push_opacity_layer(&mut self, _: f32) {
        self.layer();
    }
    fn push_blend_layer(&mut self, _: BlendMode, _: f32) {
        self.layer();
    }
    fn push_filter_layer(&mut self, _: Filter) {
        self.layer();
    }
    fn push_faint_filter_layer(&mut self, _: Filter, _: f32) {
        self.layer();
    }
    fn pop_layer(&mut self) {
        assert_eq!(self.0.pop(), Some(Open::Layer));
    }
}
