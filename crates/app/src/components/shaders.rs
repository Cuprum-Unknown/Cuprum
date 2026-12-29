//! Native NSH WGSL shaders: 2x2 modal dithering backdrop, static workspace pixel grid, and official NSH gallery Code rain.
//!
//! All shaders intentionally omit `struct Uniforms` (using only built-in `@binding(0)` `nsh`)
//! because `wgpu-hal 30.0.2` on Linux OpenGL 3.3 Core (NVIDIA) omits `glUniformBlockBinding`
//! for `@binding(1)` when `GL_ARB_shading_language_420pack` is advertised, aliasing `uniforms`
//! onto `nsh` (slot 0).

use std::sync::OnceLock;

use nsh_core::shader::Shader;

const DITHER_BACKDROP_WGSL: &str = r#"
fn shade(uv: vec2f) -> vec4f {
    let pixel = floor(uv * nsh.size * nsh.scale);
    let checker = (u32(pixel.x) + u32(pixel.y)) & 1u;
    if (checker == 0u) {
        return vec4f(0.0, 0.0, 0.0, 0.86);
    }
    return vec4f(0.0, 0.0, 0.0, 0.42);
}
"#;

/// Static 36pt workspace pixel grid with slightly brighter intersection dots on transparent ground.
/// Does not read `nsh.time`, so NSH renders it once per resize with zero ongoing GPU cost.
fn workspace_grid_wgsl(line_rgba: &str, dot_rgba: &str) -> String {
    format!(
        r#"
fn shade(uv: vec2f) -> vec4f {{
    let p = floor(uv * nsh.size * nsh.scale);
    let step_px = max(u32(floor(36.0 * nsh.scale + 0.5)), 32u);
    let gx = u32(p.x) % step_px;
    let gy = u32(p.y) % step_px;
    if (gx == 0u && gy == 0u) {{
        return {dot_rgba};
    }}
    if (gx == 0u || gy == 0u) {{
        return {line_rgba};
    }}
    return vec4f(0.0);
}}
"#
    )
}

/// Adapted directly from `longbridge/nsh/examples/gallery/demos/Shaders.tsx` (`RIPPLE` Code rain).
/// Unlit pixels return transparent `(0, 0, 0, 0)` so the Hero card's theme background shows through.
fn code_rain_wgsl(tint: &str, head_bright: &str, head_accent: &str) -> String {
    format!(
        r#"
fn hash(p: vec2f) -> f32 {{
    let q = bitcast<vec2u>(vec2i(floor(p)));
    var h = (q.x * 1597334677u) ^ (q.y * 3812015801u);
    h = h * 1664525u + 1013904223u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = h ^ (h >> 13u);
    return f32(h >> 8u) / 16777216.0;
}}

fn shade(uv: vec2f) -> vec4f {{
    // Columns of 12 x 16 pt glyphs, each falling at its own speed; half the columns stay dark.
    let g = uv * nsh.size / vec2f(12.0, 16.0);
    let cell = floor(g);
    let t = nsh.time * 0.65;
    let live = step(0.48, hash(vec2f(cell.x, 3.0)));
    let speed = 2.6 + hash(vec2f(cell.x, 1.0)) * 4.2;
    let head = t * speed + hash(vec2f(cell.x, 2.0)) * 60.0;
    let phase = fract((head - cell.y) / 36.0);
    // Short trail behind the leading glyph, then transparent until the next stream.
    let trail = pow(clamp(1.0 - phase * 2.5, 0.0, 1.0), 2.0) * live;
    let lead = step(phase, 0.028) * live;
    // 3 x 5 symmetric katakana-like pixel glyph per cell.
    let rate = 0.7 + hash(cell) * 1.1;
    let id = hash(cell + vec2f(floor(t * rate) * 13.0, 0.0)) * 4096.0;
    let f = (fract(g) - vec2f(0.2, 0.15)) / vec2f(0.6, 0.7);
    let bit = floor(f * vec2f(3.0, 5.0));
    let column = min(bit.x, 2.0 - bit.x);
    let on = step(0.5, hash(vec2f(id + column * 7.0, bit.y * 31.0 + id)))
        * step(0.0, f.x) * step(f.x, 1.0) * step(0.0, f.y) * step(f.y, 1.0);
    let is_accent = step(0.74, hash(vec2f(cell.x, 9.0)));
    let lead_ink = mix({head_bright}, {head_accent}, is_accent);
    let alpha = clamp(on * max(trail * 0.85, lead), 0.0, 1.0);
    let ink = mix({tint}, lead_ink, step(0.5, lead));
    return vec4f(clamp(ink, vec3f(0.0), vec3f(1.0)), alpha);
}}
"#
    )
}

pub(crate) fn dither_backdrop_shader() -> Option<Shader> {
    static SHADER: OnceLock<Option<Shader>> = OnceLock::new();
    SHADER
        .get_or_init(|| Shader::compile(DITHER_BACKDROP_WGSL).ok())
        .clone()
}

pub(crate) fn workspace_grid_shader(is_console: bool) -> Option<Shader> {
    static CONSOLE: OnceLock<Option<Shader>> = OnceLock::new();
    static ONE_DARK: OnceLock<Option<Shader>> = OnceLock::new();
    if is_console {
        CONSOLE
            .get_or_init(|| {
                let src = workspace_grid_wgsl(
                    "vec4f(1.0, 1.0, 1.0, 0.055)",
                    "vec4f(1.0, 1.0, 1.0, 0.16)",
                );
                Shader::compile(&src).ok()
            })
            .clone()
    } else {
        ONE_DARK
            .get_or_init(|| {
                let src = workspace_grid_wgsl(
                    "vec4f(0.67, 0.72, 0.82, 0.045)",
                    "vec4f(0.67, 0.72, 0.82, 0.13)",
                );
                Shader::compile(&src).ok()
            })
            .clone()
    }
}

pub(crate) fn code_rain_shader(is_console: bool) -> Option<Shader> {
    static CONSOLE: OnceLock<Option<Shader>> = OnceLock::new();
    static ONE_DARK: OnceLock<Option<Shader>> = OnceLock::new();
    if is_console {
        CONSOLE
            .get_or_init(|| {
                let src = code_rain_wgsl(
                    "vec3f(0.24, 0.24, 0.24)",
                    "vec3f(0.50, 0.50, 0.50)",
                    "vec3f(0.85, 0.48, 0.21)",
                );
                Shader::compile(&src).ok()
            })
            .clone()
    } else {
        ONE_DARK
            .get_or_init(|| {
                let src = code_rain_wgsl(
                    "vec3f(0.32, 0.37, 0.46)",
                    "vec3f(0.52, 0.58, 0.70)",
                    "vec3f(0.85, 0.56, 0.34)",
                );
                Shader::compile(&src).ok()
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgsl_shaders_compile_without_custom_uniform_block() {
        let dither = dither_backdrop_shader().expect("dither backdrop WGSL failed to compile");
        assert_eq!(dither.uniform_size(), 0);
        for is_console in [true, false] {
            let grid =
                workspace_grid_shader(is_console).expect("workspace grid WGSL failed to compile");
            assert!(!grid.animated(), "workspace grid shader must stay static");
            assert_eq!(
                grid.uniform_size(),
                0,
                "workspace grid shader must avoid @binding(1) Uniforms"
            );
            let rain = code_rain_shader(is_console).expect("code rain WGSL failed to compile");
            assert!(rain.animated(), "code rain shader must read nsh.time");
            assert_eq!(
                rain.uniform_size(),
                0,
                "code rain shader must avoid @binding(1) Uniforms for Linux GL 3.3 compatibility"
            );
        }
    }
}
