fn target_dimensions(
    width: u32,
    height: u32,
    orientation: Option<i16>,
    max_side: u32,
) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max_side == 0 {
        return None;
    }
    let (width, height) = match orientation {
        Some(5..=8) => (height, width),
        _ => (width, height),
    };
    let longest = width.max(height);
    if longest <= max_side {
        return Some((width, height));
    }
    let shortest = width.min(height);
    let scaled_shortest = u64::from(shortest)
        .saturating_mul(u64::from(max_side))
        .checked_div(u64::from(longest))
        .and_then(|value| u32::try_from(value.max(1)).ok())?;
    Some(if width >= height {
        (max_side, scaled_shortest)
    } else {
        (scaled_shortest, max_side)
    })
}

#[cfg(test)]
mod tests {
    use super::target_dimensions;

    #[test]
    fn heic_oriented_sizes() {
        assert_eq!(
            target_dimensions(4_032, 3_024, Some(6), 256),
            Some((192, 256))
        );
    }

    #[test]
    fn no_upscale() {
        assert_eq!(target_dimensions(320, 180, None, 512), Some((320, 180)));
    }
}
