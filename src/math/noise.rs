//! Deterministic gradient noise for procedural terrain and textures.

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn grad2(hash: u32, x: f32, y: f32) -> f32 {
    // 8 evenly spaced gradient directions.
    match hash & 7 {
        0 => x + y,
        1 => x - y,
        2 => -x + y,
        3 => -x - y,
        4 => x,
        5 => -x,
        6 => y,
        _ => -y,
    }
}

/// Perlin noise in 2D, roughly in `[-1, 1]`.
pub fn perlin2(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let xi = x.floor();
    let yi = y.floor();
    let xf = x - xi;
    let yf = y - yi;
    let xi = xi as i32 as u32;
    let yi = yi as i32 as u32;
    let u = fade(xf);
    let v = fade(yf);
    let aa = hash_u32(xi.wrapping_add(yi.wrapping_mul(374_761_393)));
    let ba = hash_u32(
        xi.wrapping_add(1)
            .wrapping_add(yi.wrapping_mul(374_761_393)),
    );
    let ab = hash_u32(xi.wrapping_add(yi.wrapping_add(1).wrapping_mul(374_761_393)));
    let bb = hash_u32(
        xi.wrapping_add(1)
            .wrapping_add(yi.wrapping_add(1).wrapping_mul(374_761_393)),
    );
    let x1 = lerp(grad2(aa, xf, yf), grad2(ba, xf - 1.0, yf), u);
    let x2 = lerp(grad2(ab, xf, yf - 1.0), grad2(bb, xf - 1.0, yf - 1.0), u);
    // Scale 8 gradients to about [-1, 1].
    lerp(x1, x2, v) * 0.7071
}

/// Value noise in 2D, in `[0, 1]`.
pub fn value_noise2(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let xi = x.floor();
    let yi = y.floor();
    let xf = fade(x - xi);
    let yf = fade(y - yi);
    let xi = xi as i32 as u32;
    let yi = yi as i32 as u32;
    let h = |ix: u32, iy: u32| {
        hash_u32(ix.wrapping_add(iy.wrapping_mul(374_761_393))) as f32 / u32::MAX as f32
    };
    let x1 = lerp(h(xi, yi), h(xi.wrapping_add(1), yi), xf);
    let x2 = lerp(
        h(xi, yi.wrapping_add(1)),
        h(xi.wrapping_add(1), yi.wrapping_add(1)),
        xf,
    );
    lerp(x1, x2, yf)
}

#[inline]
fn grad3(hash: u32, x: f32, y: f32, z: f32) -> f32 {
    // 12 edge gradients of a cube, selected by hash.
    match hash % 12 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        _ => -y - z,
    }
}

/// Perlin noise in 3D, roughly in `[-1, 1]`.
pub fn perlin3(x: f32, y: f32, z: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return 0.0;
    }
    let xi = x.floor();
    let yi = y.floor();
    let zi = z.floor();
    let xf = x - xi;
    let yf = y - yi;
    let zf = z - zi;
    let xi = xi as i32 as u32;
    let yi = yi as i32 as u32;
    let zi = zi as i32 as u32;
    let u = fade(xf);
    let v = fade(yf);
    let w = fade(zf);
    let h = |dx: u32, dy: u32, dz: u32| {
        hash_u32(
            xi.wrapping_add(dx)
                .wrapping_add(yi.wrapping_add(dy).wrapping_mul(374_761_393))
                .wrapping_add(zi.wrapping_add(dz).wrapping_mul(668_265_263)),
        )
    };
    let c000 = grad3(h(0, 0, 0), xf, yf, zf);
    let c100 = grad3(h(1, 0, 0), xf - 1.0, yf, zf);
    let c010 = grad3(h(0, 1, 0), xf, yf - 1.0, zf);
    let c110 = grad3(h(1, 1, 0), xf - 1.0, yf - 1.0, zf);
    let c001 = grad3(h(0, 0, 1), xf, yf, zf - 1.0);
    let c101 = grad3(h(1, 0, 1), xf - 1.0, yf, zf - 1.0);
    let c011 = grad3(h(0, 1, 1), xf, yf - 1.0, zf - 1.0);
    let c111 = grad3(h(1, 1, 1), xf - 1.0, yf - 1.0, zf - 1.0);
    let x00 = lerp(c000, c100, u);
    let x10 = lerp(c010, c110, u);
    let x01 = lerp(c001, c101, u);
    let x11 = lerp(c011, c111, u);
    let y0 = lerp(x00, x10, v);
    let y1 = lerp(x01, x11, v);
    lerp(y0, y1, w) * 0.7071
}

/// Fractal Brownian motion built from `perlin2`.
pub fn fbm2(x: f32, y: f32, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for _ in 0..octaves.max(1) {
        sum += perlin2(x * freq, y * freq) * amp;
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_bounded() {
        assert_eq!(perlin2(1.25, 3.5), perlin2(1.25, 3.5));
        assert_eq!(perlin3(1.25, 3.5, -2.0), perlin3(1.25, 3.5, -2.0));
        for i in 0..200 {
            let x = i as f32 * 0.173;
            let y = i as f32 * -0.091;
            let v = perlin2(x, y);
            assert!(v.is_finite() && (-1.01..=1.01).contains(&v), "{v}");
            let v = perlin3(x, y, x + y);
            assert!(v.is_finite() && (-1.01..=1.01).contains(&v), "{v}");
            let n = value_noise2(x, y);
            assert!((0.0..=1.0).contains(&n));
        }
        assert!(perlin2(f32::NAN, 1.0) == 0.0);
        let f = fbm2(0.3, 0.4, 4, 2.0, 0.5);
        assert!(f.is_finite() && (-1.01..=1.01).contains(&f));
    }
}
