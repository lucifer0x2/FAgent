// The board's texture, pixel for pixel: `origin` is the texel under the window's first pixel.
// The texture's edges meet (see `sheet.rs`).
@group(0) @binding(0) var board: texture_2d<f32>;
@group(0) @binding(1) var<uniform> origin: vec4<i32>;

@vertex
fn corner(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole viewport.
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn pixel(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(board));
    let texel = (vec2<i32>(at.xy) + origin.xy) % size;
    return textureLoad(board, (texel + size) % size, 0);
}
