//! The camera while a node is drawn that is turned or painted several times. What that means is in
//! [`crate::turns`].
use super::Encoder;
use crate::direct::Seen;
use crate::painter::Painter;
use vello_common::kurbo::Affine;

impl Encoder<'_> {
    /// The turn of node `i`. What a pattern repeats is drawn as layout has it.
    pub(super) fn turn(&self, i: usize) -> Option<Affine> {
        self.prepared.turns.of(i).filter(|_| self.tile != Some(i))
    }

    /// Has `draw` paint node `i` with all that is in it, in its own space.
    pub(super) fn in_place<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        draw: impl FnOnce(&mut Self, &mut P),
    ) {
        if !self.prepared.turns.is_one(i) {
            draw(self, p);
            return;
        }
        self.cut_whole(p, i, |e, p| match e.turn(i) {
            Some(turn) => e.moved(p, turn, draw),
            None => draw(e, p),
        });
    }

    /// Has `draw` paint node `i` once for every place it is in.
    pub(super) fn in_places<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        mut draw: impl FnMut(&mut Self, &mut P),
    ) {
        let prepared = self.prepared;
        let Some(places) = prepared.turns.places(i) else {
            draw(self, p);
            return;
        };
        for at in places {
            self.moved(p, *at, &mut draw);
        }
    }

    /// Has `draw` paint in the space that `by` brings into the one that the camera is for. No clip may be
    /// around that is still to cut its parts.
    pub(super) fn moved<P: Painter>(
        &mut self,
        p: &mut P,
        by: Affine,
        draw: impl FnOnce(&mut Self, &mut P),
    ) {
        debug_assert!(self.cut.is_empty());
        let around = self.camera;
        self.look(p, around * by);
        draw(self, p);
        self.look(p, around);
    }

    /// Draws with another `camera` of the same scale.
    pub(super) fn look<P: Painter>(&mut self, p: &mut P, camera: Affine) {
        self.camera = camera;
        self.seen = Seen::new(self.options.viewport, camera, self.device_scale);
        p.set_transform(camera);
    }
}
