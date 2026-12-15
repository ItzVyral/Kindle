// Toile média de Kindle : un triangle plein écran par widget, tout le reste
// (placement, rotation, miroir, recadrage, réglages, coins arrondis) est
// calculé par pixel. Les formules de réglage sont celles de
// kindle_core::edit::Adjustments::apply (l'export donne le même résultat).

struct Uniforms {
    bounds: vec4<f32>,      // widget, pixels physiques (x, y, w, h)
    image_rect: vec4<f32>,  // image affichée, pixels physiques
    crop: vec4<f32>,        // recadrage appliqué (espace affiché, 0..1)
    background: vec4<f32>,  // sRGB, alpha droit
    adjust: vec4<f32>,      // luminosité, contraste, saturation, opacité
    params: vec4<f32>,      // -, quarts de tour, miroir h, miroir v
    flags: vec4<f32>,       // cible sRGB, opaque forcé, plus proche voisin, damier
    lod: vec4<f32>,         // niveau de mip, édition du recadrage, échelle, -
    overlay: vec4<f32>,     // rectangle de recadrage en cours d'édition (0..1)
    accent: vec4<f32>,      // couleur des poignées (sRGB)
    radii: vec4<f32>,       // rayons par coin en px : haut-gauche, haut-droit, bas-droit, bas-gauche
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp_linear: sampler;
@group(0) @binding(3) var samp_nearest: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: VsOut;
    out.pos = vec4<f32>(corners[i], 0.0, 1.0);
    return out;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn rounded_mask(p: vec2<f32>) -> f32 {
    let half = u.bounds.zw * 0.5;
    let center = u.bounds.xy + half;
    let rel = p - center;
    let top = select(u.radii.x, u.radii.y, rel.x > 0.0);
    let bottom = select(u.radii.w, u.radii.z, rel.x > 0.0);
    let r = min(select(bottom, top, rel.y < 0.0), min(half.x, half.y));
    let q = abs(rel) - half + vec2<f32>(r);
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    return clamp(0.5 - d, 0.0, 1.0);
}

fn adjust(c: vec3<f32>) -> vec3<f32> {
    var rgb = c + vec3<f32>(u.adjust.x * 0.5);
    rgb = (rgb - vec3<f32>(0.5)) * (1.0 + u.adjust.y) + vec3<f32>(0.5);
    let l = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(l), rgb, 1.0 + u.adjust.z), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Espace affiché (après rotation/miroir) → coordonnées de texture.
fn to_source(d_in: vec2<f32>) -> vec2<f32> {
    var d = d_in;
    if (u.params.z > 0.5) { d.x = 1.0 - d.x; }
    if (u.params.w > 0.5) { d.y = 1.0 - d.y; }
    let k = u32(u.params.y + 0.5) % 4u;
    var s = d;
    if (k == 1u) { s = vec2<f32>(d.y, 1.0 - d.x); }
    else if (k == 2u) { s = vec2<f32>(1.0 - d.x, 1.0 - d.y); }
    else if (k == 3u) { s = vec2<f32>(1.0 - d.y, d.x); }
    return s;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.pos.xy;
    let mask = rounded_mask(p);
    if (mask <= 0.0) {
        discard;
    }

    var rgb = u.background.rgb;
    var alpha = u.background.a;
    let local = (p - u.image_rect.xy) / max(u.image_rect.zw, vec2<f32>(1.0));
    let inside = all(local >= vec2<f32>(0.0)) && all(local <= vec2<f32>(1.0));

    if (inside) {
        let d = u.crop.xy + local * u.crop.zw;
        let s = to_source(d);
        var texel: vec4<f32>;
        if (u.flags.z > 0.5) {
            texel = textureSampleLevel(tex, samp_nearest, s, 0.0);
        } else {
            texel = textureSampleLevel(tex, samp_linear, s, u.lod.x);
        }
        if (u.flags.y > 0.5) {
            texel.a = 1.0;
        }
        var base = rgb;
        var base_a = alpha;
        if (u.flags.w > 0.5 && texel.a < 0.999) {
            let cell = vec2<u32>(floor(p / (8.0 * u.lod.z)));
            let odd = (cell.x + cell.y) % 2u;
            base = select(vec3<f32>(0.16, 0.17, 0.20), vec3<f32>(0.22, 0.23, 0.27), odd == 1u);
            base_a = 1.0;
        }
        let c = adjust(texel.rgb);
        rgb = mix(base, c, texel.a);
        alpha = max(base_a, texel.a);

        // Édition du recadrage : assombrit l'extérieur, cadre et poignées corail.
        if (u.lod.y > 0.5) {
            let o = u.overlay;
            let in_crop = all(local >= o.xy) && all(local <= o.xy + o.zw);
            if (!in_crop) {
                rgb = rgb * 0.38;
            }
            let px = local * u.image_rect.zw;
            let r0 = o.xy * u.image_rect.zw;
            let r1 = (o.xy + o.zw) * u.image_rect.zw;
            let line = 1.5 * u.lod.z;
            let near_x = min(abs(px.x - r0.x), abs(px.x - r1.x));
            let near_y = min(abs(px.y - r0.y), abs(px.y - r1.y));
            let within_y = px.y >= r0.y - line && px.y <= r1.y + line;
            let within_x = px.x >= r0.x - line && px.x <= r1.x + line;
            if ((near_x <= line && within_y) || (near_y <= line && within_x)) {
                rgb = u.accent.rgb;
            }
            // Règle des tiers.
            if (in_crop) {
                let t = (px - r0) / max(r1 - r0, vec2<f32>(1.0));
                let w = 0.75 * u.lod.z / max(r1 - r0, vec2<f32>(1.0));
                if (abs(t.x - 1.0 / 3.0) < w.x || abs(t.x - 2.0 / 3.0) < w.x || abs(t.y - 1.0 / 3.0) < w.y || abs(t.y - 2.0 / 3.0) < w.y) {
                    rgb = mix(rgb, vec3<f32>(1.0), 0.35);
                }
            }
            // Poignées d'angle.
            let hs = 10.0 * u.lod.z;
            let th = 4.0 * u.lod.z;
            let corner = (abs(px.x - r0.x) < hs || abs(px.x - r1.x) < hs) && (abs(px.y - r0.y) < hs || abs(px.y - r1.y) < hs);
            if (corner && (near_x <= th || near_y <= th) && within_x && within_y) {
                rgb = vec3<f32>(1.0);
            }
        }
    }

    if (u.flags.x > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    let a = alpha * mask * u.adjust.w;
    return vec4<f32>(rgb * a, a);
}
