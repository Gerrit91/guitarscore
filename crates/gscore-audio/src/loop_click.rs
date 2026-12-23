//! The click that measures a hardware loop (M32): a short noise, which is found at one place
//! only in what comes back.

/// The click's length in frames.
pub(crate) const CLICK: usize = 256;
/// How alike the click and what came back must be (1: the same shape).
const ALIKE: f32 = 0.5;

/// The click at full level: the same noise every time.
pub(crate) fn click() -> Vec<f32> {
    let mut state = 0x2545_f491_u32;
    (0..CLICK)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (f64::from(state) / f64::from(u32::MAX)).mul_add(2.0, -1.0) as f32
        })
        .collect()
}

/// Where `click` is in `heard`, and at what gain (either polarity); `None` if nothing there
/// is like it.
pub(crate) fn find(heard: &[f32], click: &[f32]) -> Option<(usize, f32)> {
    let own: f32 = click.iter().map(|c| c * c).sum();
    let mut best = (0, 0.0_f32, 0.0_f32);
    for (at, window) in heard.windows(click.len()).enumerate() {
        let (mut product, mut power) = (0.0_f32, 0.0_f32);
        for (h, c) in window.iter().zip(click) {
            product += h * c;
            power += h * h;
        }
        // Rounding noise is not a click.
        if power < 1e-9 {
            continue;
        }
        let alike = product.abs() / (own * power).sqrt();
        if alike > best.1 {
            best = (at, alike, product.abs() / own);
        }
    }
    (best.1 >= ALIKE).then_some((best.0, best.2))
}
