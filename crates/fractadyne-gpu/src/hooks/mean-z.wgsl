// Mean |z|: how far from 0 each orbit stays on average, through tanh as Jux colors it, then the
// palette from the view's Offset. Choose Mean |z| under Shape (the coloring panel shows it while a
// hook reads l.shape); inside the set, the view's own color. Deep, neighboring orbits' means differ
// less: raise the Rate there.
//
// @param p1 "Rate" 0.5 64 8
// @param p2 "Sharpness" 0.25 4 1

fn custom_color(l: Lanes) -> vec3<f32> {
    if (l.inside) {
        return l.color;
    }
    return palette(tanh(l.shape * p2()) * p1() + palette_offset());
}
