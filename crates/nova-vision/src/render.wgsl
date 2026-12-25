struct View {
    matrix: mat4x4f,
    camera: vec4f,
    light: vec4f,
}

@group(0) @binding(0) var<uniform> view: View;

struct Seen {
    @builtin(position) at: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
}

@vertex
fn place(
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) x: vec4f,
    @location(4) y: vec4f,
    @location(5) z: vec4f,
) -> Seen {
    let there = vec4f(place, 1.0);
    let seen = vec3f(dot(x, there), dot(y, there), dot(z, there));
    var out: Seen;
    out.at = view.matrix * vec4f(seen, 1.0);
    out.place = seen;
    out.normal = vec3f(dot(x.xyz, normal), dot(y.xyz, normal), dot(z.xyz, normal));
    out.color = color;
    return out;
}

@fragment
fn paint(in: Seen) -> @location(0) vec4f {
    let to_camera = normalize(view.camera.xyz - in.place);
    var normal = normalize(in.normal);
    // The inside of what is open is seen too.
    if dot(normal, to_camera) < 0.0 {
        normal = -normal;
    }
    let color = pow(in.color.rgb, vec3f(2.2));
    let shine = in.color.a;
    let lit = max(dot(normal, view.light.xyz), 0.0);
    let half_way = normalize(view.light.xyz + to_camera);
    let gleam = pow(max(dot(normal, half_way), 0.0), 48.0) * shine;
    let glow = mix(vec3f(1.0), color, shine) * gleam * 0.6;
    let seen = color * (0.28 + 0.8 * lit) + glow;
    return vec4f(pow(min(seen, vec3f(1.0)), vec3f(1.0 / 2.2)), 1.0);
}
