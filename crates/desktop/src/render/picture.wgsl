// The board's texture, pixel for pixel. The texture's edges meet (see `sheet.rs`).
@group(0) @binding(0) var board: texture_2d<f32>;
// The texel under the window's first pixel, and the window's pixel where the board ends.
@group(0) @binding(1) var<uniform> place: vec4<i32>;

@vertex
fn corner(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole viewport.
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn pixel(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(at.xy);
    // Further on the texture would start over.
    if any(pixel >= place.zw) {
        return vec4<f32>();
    }
    // A view is never larger than the texture, so it goes over each edge once at most. A
    // remainder per pixel would cost more than the rest of this pass.
    let size = vec2<i32>(textureDimensions(board));
    let texel = pixel + place.xy;
    return textureLoad(board, select(texel, texel - size, texel >= size), 0);
}
