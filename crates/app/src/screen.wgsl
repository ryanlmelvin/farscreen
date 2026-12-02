// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only
// Draws the remote screen across the whole viewport. One triangle that
// overhangs the viewport covers it without a seam down the diagonal.

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var corner: Corner;
    corner.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    corner.uv = uv;
    return corner;
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;

@fragment
fn fragment(corner: Corner) -> @location(0) vec4<f32> {
    // The screen's fourth byte is a spare, not an alpha: the picture is opaque.
    return vec4<f32>(textureSample(screen, screen_sampler, corner.uv).rgb, 1.0);
}
