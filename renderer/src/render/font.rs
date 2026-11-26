use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ab_glyph::{Font as _, FontVec, GlyphId, PxScale, ScaleFont as _};

const GLYPH_CACHE_LIMIT: usize = 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub xmin: i32,
    pub ymin: i32,
    pub width: usize,
    pub height: usize,
    pub advance_width: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct LineMetrics {
    pub ascent: f32,
    pub descent: f32,
}

struct CachedGlyph {
    metrics: Metrics,
    coverage: Arc<[u8]>,
}

pub struct Font {
    font: FontVec,
    units_per_em: f32,
    glyphs: Mutex<HashMap<(GlyphId, u32), CachedGlyph>>,
}

impl Font {
    pub fn from_bytes(bytes: Vec<u8>, collection_index: u32) -> Result<Font, String> {
        let font =
            FontVec::try_from_vec_and_index(bytes, collection_index).map_err(|e| e.to_string())?;
        let units_per_em = font.units_per_em().unwrap_or(1000.0);

        Ok(Font {
            font,
            units_per_em,
            glyphs: Mutex::new(HashMap::new()),
        })
    }

    pub fn has_glyph(&self, ch: char) -> bool {
        self.font.glyph_id(ch).0 != 0
    }

    fn scale(&self, size: f32) -> PxScale {
        PxScale::from(size * self.font.height_unscaled() / self.units_per_em)
    }

    pub fn horizontal_line_metrics(&self, size: f32) -> Option<LineMetrics> {
        let scaled = self.font.as_scaled(self.scale(size));

        Some(LineMetrics {
            ascent: scaled.ascent(),
            descent: scaled.descent(),
        })
    }

    pub fn metrics(&self, ch: char, size: f32) -> Metrics {
        let id = self.font.glyph_id(ch);

        if let Some(cached) = self.glyphs.lock().unwrap().get(&(id, size.to_bits())) {
            return cached.metrics;
        }

        self.outline(id, size).0
    }

    pub fn rasterize(&self, ch: char, size: f32) -> (Metrics, Arc<[u8]>) {
        let id = self.font.glyph_id(ch);
        let key = (id, size.to_bits());

        if let Some(cached) = self.glyphs.lock().unwrap().get(&key) {
            return (cached.metrics, cached.coverage.clone());
        }

        let (metrics, outlined) = self.outline(id, size);
        let mut coverage = vec![0u8; metrics.width * metrics.height];

        if let Some(outlined) = outlined {
            outlined.draw(|x, y, value| {
                let idx = y as usize * metrics.width + x as usize;

                if let Some(pixel) = coverage.get_mut(idx) {
                    *pixel = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            });
        }

        let coverage: Arc<[u8]> = coverage.into();
        let mut glyphs = self.glyphs.lock().unwrap();

        if glyphs.len() >= GLYPH_CACHE_LIMIT {
            glyphs.clear();
        }

        glyphs.insert(
            key,
            CachedGlyph {
                metrics,
                coverage: coverage.clone(),
            },
        );

        (metrics, coverage)
    }

    fn outline(&self, id: GlyphId, size: f32) -> (Metrics, Option<ab_glyph::OutlinedGlyph>) {
        let scale = self.scale(size);
        let advance_width = self.font.as_scaled(scale).h_advance(id);
        let outlined = self.font.outline_glyph(id.with_scale(scale));

        let Some(outlined) = outlined else {
            return (
                Metrics {
                    advance_width,
                    ..Metrics::default()
                },
                None,
            );
        };

        let bounds = outlined.px_bounds();

        let metrics = Metrics {
            xmin: bounds.min.x as i32,
            ymin: -(bounds.max.y as i32),
            width: bounds.width() as usize,
            height: bounds.height() as usize,
            advance_width,
        };

        (metrics, Some(outlined))
    }
}
