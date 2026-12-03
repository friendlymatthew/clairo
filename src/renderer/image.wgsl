struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) selected: f32,
}

@group(0) @binding(0) var pixels: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@vertex
fn vs_image(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) selected: f32,
) -> VertexOutput {
    return VertexOutput(vec4f(position, 0.0, 1.0), uv, selected);
}

@fragment
fn fs_image(input: VertexOutput) -> @location(0) vec4f {
    let pixel = textureSample(pixels, image_sampler, input.uv);
    let edge = min(input.uv, vec2f(1.0) - input.uv);
    let border = 2.0 * fwidth(input.uv);
    if input.selected > 0.0 && any(edge < border) {
        return vec4f(0.12, 0.39, 0.86, 1.0);
    }
    return pixel;
}
