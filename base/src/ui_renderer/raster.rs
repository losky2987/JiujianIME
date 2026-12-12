use super::{Color, Draw, Rect, Scene, Text, vk};
use crate::windows_call::system_text_mask;
use std::io;

pub(super) fn paint(
    pixels: &mut [u8],
    extent: vk::Extent,
    scale: u32,
    format: u32,
    antialias: bool,
    scene: &Scene,
) -> io::Result<()> {
    let bgr = matches!(format, vk::FORMAT_BGRA | vk::FORMAT_BGRA_SRGB);
    let background = channels(scene.background, bgr);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        *pixel = [background[0], background[1], background[2], 255];
    }

    let mut canvas = Canvas {
        pixels,
        width: extent.width as i32,
        height: extent.height as i32,
        bgr,
    };
    for draw in &scene.draws {
        match draw {
            Draw::Rect {
                bounds,
                radius,
                color,
            } if bounds.is_visible() && color.alpha > 0 => {
                canvas.rect(
                    scaled(*bounds, scale),
                    radius * scale as f32,
                    *color,
                    antialias && scale == 1,
                );
            }
            Draw::Text {
                bounds,
                text,
                caret,
            } if bounds.is_visible()
                && text.color.alpha > 0
                && text.size.is_finite()
                && text.size > 0.0
                && (!text.content.is_empty() || caret.is_some()) =>
            {
                canvas.text(scaled(*bounds, scale), text, scale, *caret)?;
            }
            _ => {}
        }
    }
    Ok(())
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: i32,
    height: i32,
    bgr: bool,
}

impl Canvas<'_> {
    fn rect(&mut self, bounds: Rect, radius: f32, color: Color, soft_edges: bool) {
        let half_width = bounds.width * 0.5;
        let half_height = bounds.height * 0.5;
        let radius = radius.max(0.0).min(half_width.min(half_height));
        let center_x = bounds.x + half_width;
        let center_y = bounds.y + half_height;
        let start_x = (bounds.x - 0.5).floor().clamp(0.0, self.width as f32) as i32;
        let stop_x = (bounds.x + bounds.width + 0.5)
            .ceil()
            .clamp(0.0, self.width as f32) as i32;
        let start_y = (bounds.y - 0.5).floor().clamp(0.0, self.height as f32) as i32;
        let stop_y = (bounds.y + bounds.height + 0.5)
            .ceil()
            .clamp(0.0, self.height as f32) as i32;
        let channels = channels(color, self.bgr);
        for y in start_y..stop_y {
            let dy = (y as f32 + 0.5 - center_y).abs() - half_height + radius;
            for x in start_x..stop_x {
                let dx = (x as f32 + 0.5 - center_x).abs() - half_width + radius;
                let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
                let coverage = if soft_edges {
                    (0.5 - distance).clamp(0.0, 1.0)
                } else {
                    f32::from(distance <= 0.0)
                };
                let alpha = (f32::from(color.alpha) * coverage).round() as u32;
                self.blend(x, y, channels, alpha);
            }
        }
    }

    fn text(
        &mut self,
        bounds: Rect,
        text: &Text,
        scale: u32,
        caret: Option<usize>,
    ) -> io::Result<()> {
        let x = bounds.x.round() as i32;
        let y = bounds.y.round() as i32;
        let width = (bounds.width.round() as i32).min(self.width.saturating_mul(2));
        let height = (bounds.height.round() as i32).min(self.height.saturating_mul(2));
        let right = x.saturating_add(width);
        let bottom = y.saturating_add(height);
        if width <= 0
            || height <= 0
            || x >= self.width
            || y >= self.height
            || right <= 0
            || bottom <= 0
        {
            return Ok(());
        }
        if i64::from(width) * i64::from(height) > 64 * 1024 * 1024 {
            return Err(io::Error::other(
                "Text mask exceeds the renderer's size limit",
            ));
        }
        let font_size = (text.size * scale as f32).round().clamp(1.0, 4096.0) as i32;
        let mask = system_text_mask(&text.content, &text.family, font_size, width, height, caret)?;
        let channels = channels(text.color, self.bgr);
        for row in y.max(0)..bottom.min(self.height) {
            let offset = (row - y) as usize * width as usize;
            for column in x.max(0)..right.min(self.width) {
                let value = mask[offset + (column - x) as usize];
                let alpha = (u32::from(value) * u32::from(text.color.alpha) + 127) / 255;
                self.blend(column, row, channels, alpha);
            }
        }
        Ok(())
    }

    fn blend(&mut self, x: i32, y: i32, channels: [u8; 3], alpha: u32) {
        if alpha == 0 {
            return;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        for (destination, source) in self.pixels[index..index + 3].iter_mut().zip(channels) {
            *destination =
                ((u32::from(source) * alpha + u32::from(*destination) * (255 - alpha) + 127) / 255)
                    as u8;
        }
    }
}

fn channels(color: Color, bgr: bool) -> [u8; 3] {
    if bgr {
        [color.blue, color.green, color.red]
    } else {
        [color.red, color.green, color.blue]
    }
}

fn scaled(rect: Rect, scale: u32) -> Rect {
    let scale = scale as f32;
    Rect::new(
        rect.x * scale,
        rect.y * scale,
        rect.width * scale,
        rect.height * scale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_antialiased_edges_and_blends_bgra_pixels() -> io::Result<()> {
        let mut scene = Scene::new(Color::BLACK);
        scene.rect(Rect::new(0.25, 0.0, 3.0, 3.0), 0.0, Color::rgb(255, 0, 0));
        let mut pixels = [0; 4 * 4 * 4];
        paint(
            &mut pixels,
            vk::Extent {
                width: 4,
                height: 4,
            },
            1,
            vk::FORMAT_BGRA,
            true,
            &scene,
        )?;
        assert_eq!(&pixels[16..20], &[0, 0, 191, 255]);
        assert_eq!(&pixels[20..24], &[0, 0, 255, 255]);
        assert_eq!(&pixels[48..52], &[0, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn draws_distinct_glyphs_with_the_windows_font_system() -> io::Result<()> {
        let first = system_text_mask("A", "Segoe UI", 26, 40, 40, None)?;
        let second = system_text_mask("B", "Segoe UI", 26, 40, 40, None)?;
        assert!(first.iter().any(|&value| value != 0));
        assert!(second.iter().any(|&value| value != 0));
        assert_ne!(first, second);
        Ok(())
    }

    #[test]
    fn editor_caret_is_kept_inside_the_text_mask() -> io::Result<()> {
        let empty = system_text_mask("", "Segoe UI", 16, 20, 32, Some(0))?;
        assert_eq!(empty[16 * 20], 255);
        assert_eq!(empty[16 * 20 + 1], 0);

        let text = "WWWWWWWW";
        let scrolled = system_text_mask(text, "Segoe UI", 16, 20, 32, Some(text.len()))?;
        assert_eq!(scrolled[16 * 20 + 19], 255);
        Ok(())
    }
}
