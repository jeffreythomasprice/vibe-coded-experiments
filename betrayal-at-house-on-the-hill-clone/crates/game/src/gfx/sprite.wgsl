struct Camera {
    // World position of the viewport's top left.
    top_left: vec2f,
    // World to clip space.
    scale: vec2f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;

struct Instance {
    // The columns of a 2x3 affine transform from the unit square to the world.
    @location(0) x_axis: vec2f,
    @location(1) y_axis: vec2f,
    @location(2) translation: vec2f,
    @location(3) uv_min: vec2f,
    @location(4) uv_size: vec2f,
    @location(5) color: vec4f,
    @location(6) cut: vec2f,
    @location(7) flags: u32,
}

// Matching the flags of `Instance` in `renderer.rs`.
const SILHOUETTE: u32 = 1u;
const HOLLOW: u32 = 2u;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    // Where in the sprite this is, from (0, 0) to (1, 1).
    @location(2) local: vec2f,
    @location(3) @interpolate(flat) uv_min: vec2f,
    @location(4) @interpolate(flat) uv_size: vec2f,
    @location(5) @interpolate(flat) cut: vec2f,
    @location(6) @interpolate(flat) flags: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    var corners = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
        vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
    );
    let corner = corners[index];
    let world = instance.x_axis * corner.x + instance.y_axis * corner.y + instance.translation;
    let clip = vec2f(-1.0, 1.0) + (world - camera.top_left) * camera.scale * vec2f(1.0, -1.0);
    return VertexOutput(
        vec4f(clip, 0.0, 1.0),
        instance.uv_min + corner * instance.uv_size,
        instance.color,
        corner,
        instance.uv_min,
        instance.uv_size,
        instance.cut,
        instance.flags,
    );
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4f {
    let texel = textureSample(page, page_sampler, input.uv);
    // The same sprite, `cut` away from here. Sampled always, as WGSL wants sampling in
    // uniform control flow.
    let other = input.local + input.cut;
    let inside = all(other >= vec2f(0.0)) && all(other <= vec2f(1.0));
    let covering = textureSample(
        page,
        page_sampler,
        input.uv_min + clamp(other, vec2f(0.0), vec2f(1.0)) * input.uv_size,
    ).a;
    if (input.flags & SILHOUETTE) == 0u {
        return texel * input.color;
    }
    var alpha = texel.a * input.color.a;
    if (input.flags & HOLLOW) != 0u && inside {
        alpha *= 1.0 - covering;
    }
    return vec4f(input.color.rgb, alpha);
}
