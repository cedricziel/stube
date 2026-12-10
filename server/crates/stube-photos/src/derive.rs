#[cfg(test)]
fn target_dimensions(
    width: u32,
    height: u32,
    orientation: Option<i16>,
    max_side: u32,
) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max_side == 0 {
        return None;
    }
    match orientation {
        Some(5..=8) => Some((height, width)),
        _ => Some((width, height)),
    }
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
