use std::sync::{Arc, RwLock};

use skrifa::outline::pen::ControlBoundsPen;
use tiqian::common::{HashMap, HashSet};

use harfrust::{
    Direction, Feature, FontRef as HarfBuzzFontRef, Language, Script, ShapePlan, ShaperData,
    ShaperInstance, Tag, UnicodeBuffer,
};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef as SkrifaFontRef, GlyphId, MetadataProvider};
use tiqian::core::font_face::{FontFaceId, FontVariationInstance, FontVariationSetting};
use tiqian::core::geometry::{Rect, ScalarOffset, TextRange};
use tiqian::core::layout_model::{Cluster, Glyph, GlyphRun, ShapingDecisionInfo};
use tiqian::core::text::Text;
use tiqian::font::font_metrics::{FontMetricSource, FontMetricsRequest};
use tiqian::font::font_policy::{FontRole, RawFontMetrics};
use tiqian::shaping::font_backend::{
    FontBackend, FontBackendRequest, FontBackendShapingResult, FontCandidateAttempt,
};
use tiqian::shaping::replayable_font_backend::{
    FontBackendCapabilityReport, ReplayableFontCatalog, ReplayableFontFaceDescriptor,
};
use tiqian::shaping::text_shaper::ShapingResult;
use vello::kurbo::Affine;
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{Blob, Fill, FontData};
use vello::{Glyph as VelloGlyph, Scene};

const CJK_FONT_KEY: &str = "demo-cjk";
const LATIN_FONT_KEY: &str = "demo-latin";
const SERIF_FONT_KEY: &str = "demo-serif";
const MONOSPACE_FONT_KEY: &str = "demo-monospace";
const GARAMOND_FONT_KEY: &str = "demo-garamond";
const EMOJI_FONT_KEY: &str = "demo-emoji";
const CJK_FONT_BYTES: &[u8] = include_bytes!("../resources/fonts/SourceHanSansSC-VF.otf");
const LATIN_FONT_BYTES: &[u8] = include_bytes!("../resources/fonts/InterVariable.ttf");
const SERIF_FONT_BYTES: &[u8] = include_bytes!("../resources/fonts/SourceHanSerifCN-VF.otf");
const MONOSPACE_FONT_BYTES: &[u8] =
    include_bytes!("../resources/fonts/FiraCodeNerdFont-Regular.ttf");
const GARAMOND_FONT_BYTES: &[u8] =
    include_bytes!("../resources/fonts/EBGaramond-VariableFont_wght.ttf");
const EMOJI_FONT_BYTES: &[u8] = include_bytes!("../resources/fonts/NotoColorEmoji-Regular.ttf");

#[derive(Clone)]
pub struct DemoFontCatalog {
    faces: HashMap<&'static str, DemoFontFace>,
    descriptors: Vec<ReplayableFontFaceDescriptor>,
    capability_report: FontBackendCapabilityReport,
}

#[derive(Clone)]
struct DemoFontFace {
    key: &'static str,
    family: &'static str,
    bytes: &'static [u8],
    render_data: FontData,
    units_per_em: u32,
    metrics: TableMetrics,
    weight_axis: Option<WeightAxis>,
    /// 复用 harfrust 的 OpenType 表缓存，避免每次 shaping 重解析整本字体的 GSUB/GPOS。
    shaper_data: Arc<ShaperData>,
    /// 按字重位模式缓存变体实例，避免重复计算变体轴坐标。
    shaper_instances: Arc<RwLock<HashMap<u32, Arc<ShaperInstance>>>>,
    /// 按 `(glyph_id, weight_bits)` 缓存未缩放的字形边界，命中时直接按 `scale` 缩放。
    unscaled_bounds_cache: Arc<RwLock<HashMap<(u32, u32), Option<Rect>>>>,
    /// 按 `(weight_bits, direction, script, locale, features)` 缓存编译后的 `ShapePlan`。
    shape_plans: Arc<RwLock<Vec<(ShapePlanKey, Arc<ShapePlan>)>>>,
    /// 按字重位模式缓存 `FontFaceId`，避免每次 shaping 重建 `String` 与变体向量。
    face_ids: Arc<RwLock<Vec<(u32, FontFaceId)>>>,
}

#[derive(Clone, PartialEq, Eq)]
struct ShapePlanKey {
    weight_bits: u32,
    direction: Direction,
    script: Script,
    locale: String,
    features: Vec<String>,
}

#[derive(Clone, Copy)]
struct WeightAxis {
    minimum: f32,
    maximum: f32,
}

#[derive(Clone, Copy)]
struct TableMetrics {
    ascent: i16,
    descent: i16,
    leading: i16,
    typo_ascent: Option<i16>,
    typo_descent: Option<i16>,
}

impl DemoFontCatalog {
    pub fn load() -> Result<Self, String> {
        let cjk = DemoFontFace::load(CJK_FONT_KEY, "Source Han Sans SC", CJK_FONT_BYTES)?;
        let latin = DemoFontFace::load(LATIN_FONT_KEY, "Inter", LATIN_FONT_BYTES)?;
        let serif = DemoFontFace::load(SERIF_FONT_KEY, "Source Han Serif CN", SERIF_FONT_BYTES)?;
        let monospace = DemoFontFace::load(
            MONOSPACE_FONT_KEY,
            "FiraCode Nerd Font",
            MONOSPACE_FONT_BYTES,
        )?;
        let garamond = DemoFontFace::load(GARAMOND_FONT_KEY, "EB Garamond", GARAMOND_FONT_BYTES)?;
        let emoji = DemoFontFace::load(EMOJI_FONT_KEY, "Noto Color Emoji", EMOJI_FONT_BYTES)?;
        let faces = HashMap::from([
            (CJK_FONT_KEY, cjk),
            (LATIN_FONT_KEY, latin),
            (SERIF_FONT_KEY, serif),
            (MONOSPACE_FONT_KEY, monospace),
            (GARAMOND_FONT_KEY, garamond),
            (EMOJI_FONT_KEY, emoji),
        ]);
        let descriptors: Vec<_> = faces.values().map(DemoFontFace::descriptor).collect();
        let capability_report = FontBackendCapabilityReport::new(
            "ParagraphDemoHarfRustFontBackend".to_owned(),
            "controlled-font-bytes".to_owned(),
            descriptors.clone(),
        );
        Ok(Self {
            faces,
            descriptors,
            capability_report,
        })
    }

    pub fn validate_demo_faces(&self) -> Result<(), String> {
        for face in self.faces.values() {
            SkrifaFontRef::new(face.bytes)
                .map_err(|_| format!("font validation failed: {}", face.family))?;
            HarfBuzzFontRef::new(face.bytes)
                .map_err(|_| format!("font validation failed: {}", face.family))?;
            face.weight_for(400)?;
        }
        Ok(())
    }

    fn face_for_key(&self, key: &str) -> &DemoFontFace {
        self.faces
            .get(key)
            .unwrap_or_else(|| panic!("paragraph-demo received unknown font key: {key}"))
    }

    fn role_default_face(&self, role: FontRole) -> &DemoFontFace {
        self.face_for_key(match role {
            FontRole::WesternText => LATIN_FONT_KEY,
            FontRole::Emoji => EMOJI_FONT_KEY,
            FontRole::CjkText | FontRole::CjkPunctuation | FontRole::Symbol | FontRole::Unknown => {
                CJK_FONT_KEY
            }
        })
    }

    fn candidate_faces(&self, request: &FontBackendRequest) -> Vec<&DemoFontFace> {
        if request.role == FontRole::Emoji {
            return vec![self.face_for_key(EMOJI_FONT_KEY)];
        }
        let mut keys = Vec::new();
        for family in &request.style.font_families {
            let key = match family.as_str() {
                "Source Han Sans SC" if request.role != FontRole::WesternText => Some(CJK_FONT_KEY),
                "Inter"
                | "serif"
                | "Source Han Serif CN"
                | "monospace"
                | "FiraCode Nerd Font"
                | "EB Garamond" => self.face_key_for_family(family),
                "emoji" | "Noto Color Emoji" => Some(EMOJI_FONT_KEY),
                _ => None,
            };
            if let Some(key) = key
                && !keys.contains(&key)
            {
                keys.push(key);
            }
        }
        let default = self.role_default_face(request.role).key;
        if !keys.contains(&default) {
            keys.push(default);
        }
        keys.into_iter().map(|key| self.face_for_key(key)).collect()
    }

    fn face_key_for_family(&self, family: &str) -> Option<&'static str> {
        match family {
            "Inter" => Some(LATIN_FONT_KEY),
            "serif" | "Source Han Serif CN" => Some(SERIF_FONT_KEY),
            "monospace" | "FiraCode Nerd Font" => Some(MONOSPACE_FONT_KEY),
            "EB Garamond" => Some(GARAMOND_FONT_KEY),
            _ => None,
        }
    }

    fn face_for_id(&self, id: &FontFaceId) -> &DemoFontFace {
        assert_eq!(
            id.collection_index(),
            0,
            "paragraph-demo does not contain font collections"
        );
        self.face_for_key(id.resource_id())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_glyph(
        &self,
        scene: &mut Scene,
        transform: Affine,
        render_font_face: &FontFaceId,
        glyph_id: u32,
        font_size: f32,
        origin_x: f32,
        origin_y: f32,
        color: AlphaColor<Srgb>,
    ) -> Result<(), String> {
        let face = self.face_for_id(render_font_face);
        let weight = face.weight_from_id(render_font_face)?;
        let font = SkrifaFontRef::new(face.bytes)
            .map_err(|_| format!("font decode failed during glyph replay: {}", face.family))?;
        let location = match face.weight_axis {
            Some(axis) if weight >= axis.minimum && weight <= axis.maximum => {
                font.axes().location([("wght", weight)])
            }
            Some(axis) => {
                return Err(format!(
                    "render weight {weight} is outside {} wght axis [{:.0}, {:.0}]",
                    face.family, axis.minimum, axis.maximum
                ));
            }
            None if weight == 400.0 => font.axes().location(Vec::<(&str, f32)>::new()),
            None => {
                return Err(format!(
                    "font {} cannot replay non-regular face {render_font_face}",
                    face.family
                ));
            }
        };
        let normalized_coords: Vec<vello::NormalizedCoord> = location
            .coords()
            .iter()
            .map(|coord| (coord.to_f32() * 16384.0) as i16)
            .collect();
        scene
            .draw_glyphs(&face.render_data)
            .transform(transform)
            .font_size(font_size)
            .normalized_coords(&normalized_coords)
            .hint(false)
            .brush(color)
            .draw(
                Fill::NonZero,
                [VelloGlyph {
                    id: glyph_id,
                    x: origin_x,
                    y: origin_y,
                }]
                .into_iter(),
            );
        Ok(())
    }
}

impl DemoFontFace {
    fn load(key: &'static str, family: &'static str, bytes: &'static [u8]) -> Result<Self, String> {
        SkrifaFontRef::new(bytes).map_err(|_| format!("font decode failed: {family}"))?;
        let hb_font =
            HarfBuzzFontRef::new(bytes).map_err(|_| format!("font decode failed: {family}"))?;
        let shaper_data = Arc::new(ShaperData::new(&hb_font));
        let units_per_em = units_per_em(bytes)
            .ok_or_else(|| format!("font has no valid units-per-em: {family}"))?;
        let metrics = table_metrics(bytes)
            .ok_or_else(|| format!("font has no readable hhea metrics: {family}"))?;
        Ok(Self {
            key,
            family,
            bytes,
            render_data: FontData::new(Blob::new(Arc::new(bytes.to_vec())), 0),
            units_per_em,
            metrics,
            weight_axis: weight_axis(bytes),
            shaper_data,
            shaper_instances: Arc::new(RwLock::new(HashMap::new())),
            unscaled_bounds_cache: Arc::new(RwLock::new(HashMap::new())),
            shape_plans: Arc::new(RwLock::new(Vec::new())),
            face_ids: Arc::new(RwLock::new(Vec::new())),
        })
    }

    /// 获取或按字重构建缓存的 `ShaperInstance`。
    fn shaper_instance(&self, font: &HarfBuzzFontRef<'_>, weight: f32) -> Option<Arc<ShaperInstance>> {
        self.weight_axis?;
        let key = weight.to_bits();
        if let Ok(cache) = self.shaper_instances.read()
            && let Some(instance) = cache.get(&key)
        {
            return Some(Arc::clone(instance));
        }
        let instance = Arc::new(ShaperInstance::from_variations(
            font,
            [harfrust::Variation {
                tag: Tag::new(b"wght"),
                value: weight,
            }],
        ));
        if let Ok(mut cache) = self.shaper_instances.write() {
            return Some(Arc::clone(cache.entry(key).or_insert(instance)));
        }
        Some(instance)
    }

    fn weight_for(&self, requested: i32) -> Result<f32, String> {
        let requested = requested as f32;
        match self.weight_axis {
            Some(axis) if requested >= axis.minimum && requested <= axis.maximum => Ok(requested),
            Some(axis) => Err(format!(
                "font weight {requested} is outside {} wght axis [{:.0}, {:.0}]",
                self.family, axis.minimum, axis.maximum
            )),
            None if requested == 400.0 => Ok(requested),
            None => Err(format!(
                "font {} has no wght axis for requested weight {requested}",
                self.family
            )),
        }
    }

    fn face_id(&self, weight: f32) -> FontFaceId {
        let key = weight.to_bits();
        if let Ok(cache) = self.face_ids.read()
            && let Some((_, id)) = cache.iter().find(|(cached, _)| *cached == key)
        {
            return id.clone();
        }
        let variation_instance =
            self.weight_axis
                .map_or_else(FontVariationInstance::default, |_| {
                    FontVariationInstance::new(vec![FontVariationSetting::new(
                        "wght".to_owned(),
                        weight,
                    )])
                });
        let id = FontFaceId::new(self.key.to_owned(), 0, variation_instance);
        if let Ok(mut cache) = self.face_ids.write() {
            if let Some((_, existing)) = cache.iter().find(|(cached, _)| *cached == key) {
                return existing.clone();
            }
            cache.push((key, id.clone()));
        }
        id
    }

    /// 获取或构建缓存的 `ShapePlan`，避免每次 shaping 重新编译 OpenType feature map。
    fn shape_plan(
        &self,
        shaper: &harfrust::Shaper<'_>,
        weight: f32,
        direction: Direction,
        script: Script,
        locale: &str,
        language: &Language,
        features: &[String],
        feature_values: &[Feature],
    ) -> Arc<ShapePlan> {
        let weight_bits = weight.to_bits();
        if let Ok(cache) = self.shape_plans.read()
            && let Some((_, plan)) = cache.iter().find(|(key, _)| {
                key.weight_bits == weight_bits
                    && key.direction == direction
                    && key.script == script
                    && key.locale == locale
                    && key.features.as_slice() == features
            })
        {
            return Arc::clone(plan);
        }
        let plan = Arc::new(ShapePlan::new(
            shaper,
            direction,
            Some(script),
            Some(language),
            feature_values,
        ));
        if let Ok(mut cache) = self.shape_plans.write() {
            if let Some((_, existing)) = cache.iter().find(|(key, _)| {
                key.weight_bits == weight_bits
                    && key.direction == direction
                    && key.script == script
                    && key.locale == locale
                    && key.features.as_slice() == features
            }) {
                return Arc::clone(existing);
            }
            cache.push((
                ShapePlanKey {
                    weight_bits,
                    direction,
                    script,
                    locale: locale.to_owned(),
                    features: features.to_vec(),
                },
                Arc::clone(&plan),
            ));
        }
        plan
    }

    fn weight_from_id(&self, id: &FontFaceId) -> Result<f32, String> {
        let settings = id.variation_instance().settings();
        match self.weight_axis {
            Some(_) if settings.len() == 1 && settings[0].tag() == "wght" => {
                self.weight_for(settings[0].value() as i32)
            }
            Some(_) => Err(format!(
                "font {} requires one wght variation setting",
                self.family
            )),
            None if settings.is_empty() => Ok(400.0),
            None => Err(format!("font {} has no variation axes", self.family)),
        }
    }

    fn descriptor(&self) -> ReplayableFontFaceDescriptor {
        let roles = match self.key {
            CJK_FONT_KEY => HashSet::from([
                FontRole::CjkText,
                FontRole::CjkPunctuation,
                FontRole::Symbol,
                FontRole::Unknown,
            ]),
            LATIN_FONT_KEY | SERIF_FONT_KEY | MONOSPACE_FONT_KEY | GARAMOND_FONT_KEY => {
                HashSet::from([FontRole::WesternText])
            }
            EMOJI_FONT_KEY => HashSet::from([FontRole::Emoji]),
            _ => unreachable!("paragraph-demo contains only controlled faces"),
        };
        ReplayableFontFaceDescriptor::new(
            self.face_id(400.0),
            HashSet::from([self.family.to_owned(), self.key.to_owned()]),
            roles,
            self.key.to_owned(),
        )
    }

    fn shape(&self, input: &FontBackendRequest, features: &[String]) -> RawShaping {
        let weight = self
            .weight_for(input.style.font_weight)
            .unwrap_or_else(|error| panic!("paragraph-demo shaping failed: {error}"));
        let font = HarfBuzzFontRef::new(self.bytes).unwrap_or_else(|_| {
            panic!(
                "paragraph-demo shaping failed: {} cannot decode",
                self.family
            )
        });
        let instance = self.shaper_instance(&font, weight);
        let shaper = self
            .shaper_data
            .shaper(&font)
            .instance(instance.as_deref())
            .build();
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(input.display_text.as_str());
        buffer.guess_segment_properties();
        buffer.set_direction(Direction::LeftToRight);
        if let Some(script) = input.script.and_then(|tag| tag.parse().ok()) {
            buffer.set_script(script);
        }
        let language: Language = input
            .style
            .locale
            .parse()
            .unwrap_or_else(|_| "c".parse().unwrap());
        buffer.set_language(language.clone());
        let direction = buffer.direction();
        let script = buffer.script();
        let feature_values: Vec<_> = features
            .iter()
            .map(|feature| Feature::new(Tag::new(&tag_bytes(feature)), feature_value(feature), ..))
            .collect();
        let plan = self.shape_plan(
            &shaper,
            weight,
            direction,
            script,
            input.style.locale.as_str(),
            &language,
            features,
            &feature_values,
        );
        let output = shaper.shape(
            buffer,
            harfrust::ShapeOptions::new()
                .plan(Some(&plan))
                .features(&feature_values),
        );
        let scale = input.style.font_size / self.units_per_em as f32;
        let mut pen_x = 0_i64;
        let mut glyphs = Vec::with_capacity(output.len());
        for (info, position) in output.glyph_infos().iter().zip(output.glyph_positions()) {
            let x = (pen_x + i64::from(position.x_offset)) as f32 * scale;
            let y = -position.y_offset as f32 * scale;
            let advance = position.x_advance as f32 * scale;
            glyphs.push(RawGlyph {
                id: info.glyph_id,
                cluster: input
                    .display_text
                    .scalar_offset_at(info.cluster as usize)
                    .unwrap_or_else(|| {
                        panic!(
                            "paragraph-demo received invalid HarfRust UTF-8 byte cluster {}",
                            info.cluster
                        )
                    }),
                advance,
                x,
                pen_x,
                x_offset: position.x_offset,
                y,
                bounds: self.glyph_bounds(info.glyph_id, weight, scale),
            });
            pen_x += i64::from(position.x_advance);
        }
        RawShaping {
            glyphs,
            advance: pen_x as f32 * scale,
            scale,
        }
    }

    fn glyph_bounds(&self, glyph_id: u32, weight: f32, scale: f32) -> Option<Rect> {
        let key = (glyph_id, weight.to_bits());
        let unscaled = if let Ok(cache) = self.unscaled_bounds_cache.read()
            && let Some(cached) = cache.get(&key)
        {
            *cached
        } else {
            let computed = self.compute_unscaled_glyph_bounds(glyph_id, weight);
            if let Ok(mut cache) = self.unscaled_bounds_cache.write() {
                cache.insert(key, computed);
            }
            computed
        }?;
        Some(Rect {
            left: unscaled.left * scale,
            top: unscaled.top * scale,
            right: unscaled.right * scale,
            bottom: unscaled.bottom * scale,
        })
    }

    /// 计算未缩放（`Size::unscaled()`）下的字形边界框，供缓存复用。
    fn compute_unscaled_glyph_bounds(&self, glyph_id: u32, weight: f32) -> Option<Rect> {
        let font = SkrifaFontRef::new(self.bytes).ok()?;
        let location = match self.weight_axis {
            Some(_) => font.axes().location([("wght", weight)]),
            None => font.axes().location(Vec::<(&str, f32)>::new()),
        };
        if let Some(color_glyph) = font.color_glyphs().get(GlyphId::new(glyph_id))
            && let Some(bounds) =
                color_glyph.bounding_box(LocationRef::new(location.coords()), Size::unscaled())
        {
            return Some(Rect {
                left: bounds.x_min,
                top: -bounds.y_max,
                right: bounds.x_max,
                bottom: -bounds.y_min,
            });
        }
        let glyph = font.outline_glyphs().get(GlyphId::new(glyph_id))?;
        let mut pen = ControlBoundsPen::new();
        glyph
            .draw(
                skrifa::outline::DrawSettings::unhinted(
                    Size::unscaled(),
                    LocationRef::new(location.coords()),
                ),
                &mut pen,
            )
            .ok()?;
        let bounds = pen.bounding_box()?;
        Some(Rect {
            left: bounds.x_min,
            top: -bounds.y_max,
            right: bounds.x_max,
            bottom: -bounds.y_min,
        })
    }
}

impl DemoFontCatalog {
    fn shape_one_face(
        &self,
        input: &FontBackendRequest,
        face: &DemoFontFace,
    ) -> (FontFaceId, ShapingResult, u32) {
        let weight = face
            .weight_for(input.style.font_weight)
            .unwrap_or_else(|error| panic!("paragraph-demo shaping failed: {error}"));
        let font_face = face.face_id(weight);
        let features = input.open_type_features.clone();
        let shaped = face.shape(input, &features);
        let halt = if input.role == FontRole::CjkPunctuation
            && !features.iter().any(|feature| feature.starts_with("halt"))
        {
            let mut halt_features = features.clone();
            halt_features.push("halt=1".to_owned());
            Some(face.shape(input, &halt_features))
        } else {
            None
        };
        let halt_matches = halt
            .as_ref()
            .filter(|candidate| candidate.glyphs.len() == shaped.glyphs.len());
        let display_length = input.display_text.scalar_len();
        let clusters: Vec<ClusteredGlyphs> = if input.role == FontRole::CjkText
            && input.range.length() > 1
            && display_length.value() == input.range.length()
        {
            let mut grouped = Vec::with_capacity(input.range.length() as usize);
            let mut index = 0;
            while index < shaped.glyphs.len() {
                let cluster_start = shaped.glyphs[index].cluster;
                let mut end_index = index + 1;
                while end_index < shaped.glyphs.len()
                    && shaped.glyphs[end_index].cluster == cluster_start
                {
                    end_index += 1;
                }
                let cluster_end = if end_index < shaped.glyphs.len() {
                    shaped.glyphs[end_index].cluster
                } else {
                    display_length
                };
                if cluster_end <= cluster_start {
                    grouped.clear();
                    break;
                }
                let range = TextRange::new(
                    input.range.start() + cluster_start.value(),
                    input.range.start() + cluster_end.value(),
                );
                let origin_pen_x = shaped.glyphs[index].pen_x;
                let group = clustered_glyph_group(
                    range,
                    cluster_start,
                    cluster_end,
                    &shaped.glyphs[index..end_index],
                    halt_matches.map(|candidate| candidate.glyphs.as_slice()),
                    origin_pen_x,
                    shaped.scale,
                    &font_face,
                );
                grouped.push(group);
                index = end_index;
            }
            if grouped.is_empty() {
                vec![clustered_glyph_group(
                    input.range,
                    ScalarOffset::ZERO,
                    display_length,
                    &shaped.glyphs,
                    halt_matches.map(|candidate| candidate.glyphs.as_slice()),
                    0,
                    shaped.scale,
                    &font_face,
                )]
            } else {
                grouped
            }
        } else {
            vec![clustered_glyph_group(
                input.range,
                ScalarOffset::ZERO,
                display_length,
                &shaped.glyphs,
                halt_matches.map(|candidate| candidate.glyphs.as_slice()),
                0,
                shaped.scale,
                &font_face,
            )]
        };
        let glyphs: Vec<_> = clusters
            .iter()
            .flat_map(|cluster| cluster.glyphs.iter().cloned())
            .collect();
        let missing_glyphs = glyphs.iter().filter(|glyph| glyph.id == 0).count() as u32;
        let glyphs_without_ink_bounds =
            glyphs.iter().filter(|glyph| glyph.bounds.is_none()).count() as i32;
        let decision = ShapingDecisionInfo::builder(input.range)
            .glyphs_without_ink_bounds(glyphs_without_ink_bounds)
            .missing_glyphs(missing_glyphs as i32);
        let decision = tiqian::with_debug_info!(
            decision.debug_info(tiqian::core::layout_model::ShapingDecisionDebugInfo {
                source_text: Text::from(input.text.slice(input.range)),
                display_text: input.display_text.clone(),
                font_face: Some(font_face.clone()),
                glyph_count: glyphs.len() as i32,
                advance: shaped.advance,
                source: format!(
                    "{:?}",
                    tiqian::shaping::text_shaper::ShapingSource::HarfBuzz
                ),
                reason: "ParagraphDemoHarfRustFontBackend:complete-shaping".to_owned(),
                script: None,
                language: Some(input.style.locale.clone()),
                strategy: None,
                feature_evidence: (!features.is_empty()).then(|| {
                    features
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                }),
            }),
            decision
        )
        .build();
        let result = ShapingResult::with_decisions(
            clusters
                .iter()
                .map(|cluster| {
                    Cluster::with_display_text(
                        cluster.range,
                        Text::from(input.text.slice(cluster.range)),
                        Text::from(
                            input
                                .display_text
                                .slice_offsets(cluster.display_start, cluster.display_end),
                        ),
                        font_face.clone(),
                        cluster.advance,
                    )
                })
                .collect(),
            vec![GlyphRun::with_open_type_features(
                input.range,
                font_face.clone(),
                glyphs,
                shaped.advance,
                features,
            )],
            vec![decision],
        );
        (font_face, result, missing_glyphs)
    }
}

impl ReplayableFontCatalog for DemoFontCatalog {
    fn faces(&self) -> &[ReplayableFontFaceDescriptor] {
        &self.descriptors
    }

    fn capability_report(&self) -> &FontBackendCapabilityReport {
        &self.capability_report
    }

    fn face(&self, id: &FontFaceId) -> Option<&ReplayableFontFaceDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.id.resource_id() == id.resource_id())
    }
}

impl FontBackend for DemoFontCatalog {
    fn shape(&self, input: &FontBackendRequest) -> FontBackendShapingResult {
        let mut attempts = Vec::new();
        let mut preferred = None;
        for face in self.candidate_faces(input) {
            let (font_face, shaping, missing_glyphs) = self.shape_one_face(input, face);
            attempts.push(FontCandidateAttempt::new(
                face.key.to_owned(),
                font_face.clone(),
                missing_glyphs,
            ));
            if missing_glyphs == 0 {
                return FontBackendShapingResult::new(font_face, shaping, attempts);
            }
            if preferred.is_none() {
                preferred = Some((font_face, shaping));
            }
        }
        let (font_face, shaping) =
            preferred.expect("paragraph-demo candidate list must not be empty");
        FontBackendShapingResult::new(font_face, shaping, attempts)
    }

    fn metrics(&self, request: &FontMetricsRequest) -> RawFontMetrics {
        let face = self.face_for_id(&request.face);
        face.weight_from_id(&request.face)
            .unwrap_or_else(|error| panic!("paragraph-demo metrics failed: {error}"));
        let scale = request.font_size / face.units_per_em as f32;
        RawFontMetrics {
            ascent: face.metrics.ascent as f32 * scale,
            descent: -(face.metrics.descent as f32) * scale,
            leading: face.metrics.leading as f32 * scale,
            source: FontMetricSource::RawTables,
            typo_ascent: face.metrics.typo_ascent.map(|value| value as f32 * scale),
            typo_descent: face
                .metrics
                .typo_descent
                .map(|value| -(value as f32) * scale),
        }
    }
}

struct RawShaping {
    glyphs: Vec<RawGlyph>,
    advance: f32,
    scale: f32,
}

#[derive(Clone)]
struct RawGlyph {
    id: u32,
    cluster: ScalarOffset,
    advance: f32,
    x: f32,
    /// 该字形绘制前的整数笔触横坐标，用于多 cluster 拆分时避免浮点累加误差。
    pen_x: i64,
    x_offset: i32,
    y: f32,
    bounds: Option<Rect>,
}

struct ClusteredGlyphs {
    range: TextRange,
    display_start: ScalarOffset,
    display_end: ScalarOffset,
    advance: f32,
    glyphs: Vec<Glyph>,
}

#[allow(clippy::too_many_arguments)]
fn clustered_glyph_group(
    range: TextRange,
    display_start: ScalarOffset,
    display_end: ScalarOffset,
    glyphs: &[RawGlyph],
    halt: Option<&[RawGlyph]>,
    origin_pen_x: i64,
    scale: f32,
    render_font_face: &FontFaceId,
) -> ClusteredGlyphs {
    let advance = glyphs.iter().map(|glyph| glyph.advance).sum();
    let glyphs = glyphs
        .iter()
        .map(|glyph| {
            let halt_glyph = halt.and_then(|candidate| {
                candidate
                    .iter()
                    .find(|value| value.cluster == glyph.cluster && value.id == glyph.id)
            });
            let local_x = (glyph.pen_x - origin_pen_x + i64::from(glyph.x_offset)) as f32 * scale;
            Glyph::builder(glyph.id, range, glyph.advance)
                .x(local_x)
                .y(glyph.y)
                .render_font_face(Some(render_font_face.clone()))
                .bounds(glyph.bounds)
                .halt_advance(halt_glyph.map(|value| value.advance))
                .halt_placement_x(halt_glyph.map(|value| value.x - glyph.x))
                .build()
        })
        .collect();
    ClusteredGlyphs {
        range,
        display_start,
        display_end,
        advance,
        glyphs,
    }
}

fn tag_bytes(feature: &str) -> [u8; 4] {
    let mut tag = [b' '; 4];
    for (slot, byte) in tag.iter_mut().zip(feature.bytes()) {
        if byte == b'=' {
            break;
        }
        *slot = byte;
    }
    tag
}

fn feature_value(feature: &str) -> u32 {
    feature
        .split_once('=')
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(1)
}

fn table<'a>(bytes: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = usize::from(u16_at(bytes, 4)?);
    for index in 0..count {
        let record = 12 + index * 16;
        if bytes.get(record..record + 4)? != tag {
            continue;
        }
        let offset = usize::try_from(u32_at(bytes, record + 8)?).ok()?;
        let length = usize::try_from(u32_at(bytes, record + 12)?).ok()?;
        return bytes.get(offset..offset.checked_add(length)?);
    }
    None
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn i16_at(bytes: &[u8], offset: usize) -> Option<i16> {
    Some(i16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn i32_at(bytes: &[u8], offset: usize) -> Option<i32> {
    Some(i32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn units_per_em(bytes: &[u8]) -> Option<u32> {
    let value = u16_at(table(bytes, b"head")?, 18)?;
    (16..=16384).contains(&value).then_some(u32::from(value))
}

fn table_metrics(bytes: &[u8]) -> Option<TableMetrics> {
    let hhea = table(bytes, b"hhea")?;
    let os2 = table(bytes, b"OS/2");
    Some(TableMetrics {
        ascent: i16_at(hhea, 4)?,
        descent: i16_at(hhea, 6)?,
        leading: i16_at(hhea, 8)?,
        typo_ascent: os2.and_then(|value| i16_at(value, 68)),
        typo_descent: os2.and_then(|value| i16_at(value, 70)),
    })
}

fn weight_axis(bytes: &[u8]) -> Option<WeightAxis> {
    let fvar = table(bytes, b"fvar")?;
    if u16_at(fvar, 0)? != 1 || fvar.len() < 16 || u16_at(fvar, 10)? != 20 {
        return None;
    }
    let data_offset = usize::from(u16_at(fvar, 4)?);
    let count = usize::from(u16_at(fvar, 8)?);
    for index in 0..count {
        let axis = data_offset.checked_add(index.checked_mul(20)?)?;
        if fvar.get(axis..axis + 4)? != b"wght" {
            continue;
        }
        let minimum = fixed_at(fvar, axis + 4)?;
        let maximum = fixed_at(fvar, axis + 12)?;
        return Some(WeightAxis {
            minimum: minimum.min(maximum),
            maximum: minimum.max(maximum),
        });
    }
    None
}

fn fixed_at(bytes: &[u8], offset: usize) -> Option<f32> {
    Some(i32_at(bytes, offset)? as f32 / 65536.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiqian::core::geometry::text_range;
    use tiqian::core::text_model::TextStyle;

    fn request(text: &str, role: FontRole, style: TextStyle) -> FontBackendRequest {
        let text = Text::from(text);
        FontBackendRequest::new(
            text.clone(),
            text_range(0, text.scalar_len().value()),
            style,
            role,
        )
    }

    #[test]
    fn controlled_faces_shape_and_measure_their_own_roles() {
        let catalog = DemoFontCatalog::load().unwrap();
        catalog.validate_demo_faces().unwrap();
        let result = catalog.shape(&request("中文", FontRole::CjkText, TextStyle::default()));
        assert_eq!(result.face.resource_id(), CJK_FONT_KEY);
        assert_eq!(
            result.selected_attempt().unwrap().candidate_key,
            CJK_FONT_KEY
        );
        assert!(
            result.shaping.glyph_runs[0]
                .glyphs
                .iter()
                .all(|glyph| glyph.id != 0)
        );
        assert!(result.shaping.glyph_runs[0].glyphs.iter().all(|glyph| {
            glyph.render_font_face.as_ref() == Some(&result.face) && glyph.bounds.is_some()
        }));
        let metrics = catalog.metrics(&FontMetricsRequest::new(
            result.face,
            16.0,
            FontRole::CjkText,
            "zh-Hans".to_owned(),
        ));
        assert!(metrics.ascent > 0.0 && metrics.descent > 0.0);
        assert!(metrics.typo_ascent.is_some() && metrics.typo_descent.is_some());
    }

    #[test]
    fn explicit_sample_font_families_select_their_controlled_faces() {
        let catalog = DemoFontCatalog::load().unwrap();
        for (family, text, expected_key) in [
            ("serif", "serif", SERIF_FONT_KEY),
            ("monospace", "monospace-note.txt", MONOSPACE_FONT_KEY),
        ] {
            let shaped = catalog.shape(&request(
                text,
                FontRole::WesternText,
                TextStyle::builder()
                    .font_families(vec![family.to_owned()])
                    .build(),
            ));
            assert!(shaped.shaping.glyph_runs[0].glyphs.iter().all(
                |glyph| glyph.id != 0 && glyph.render_font_face.as_ref() == Some(&shaped.face)
            ));
            assert_eq!(shaped.face.resource_id(), expected_key);
        }
    }

    #[test]
    fn cjk_feature_shapes_preserve_replay_evidence() {
        let catalog = DemoFontCatalog::load().unwrap();
        let halt = catalog.shape(
            &FontBackendRequest::builder(
                "（".into(),
                text_range(0, 1),
                TextStyle::default(),
                FontRole::CjkPunctuation,
            )
            .open_type_features(vec!["fwid=1".to_owned()])
            .build(),
        );
        assert_eq!(
            halt.shaping.glyph_runs[0].open_type_features,
            vec!["fwid=1"]
        );
        tiqian::with_debug_info!(
            assert_eq!(
                halt.shaping.decisions[0].debug.feature_evidence.as_deref(),
                Some("fwid=1")
            ),
            ()
        );
        assert!(
            halt.shaping.glyph_runs[0]
                .glyphs
                .iter()
                .all(|glyph| glyph.halt_advance.is_some())
        );

        let vertical = catalog.shape(
            &FontBackendRequest::builder(
                "ㄅ".into(),
                text_range(0, 1),
                TextStyle::default(),
                FontRole::CjkText,
            )
            .open_type_features(vec!["vert=1".to_owned()])
            .build(),
        );
        assert_eq!(
            vertical.shaping.glyph_runs[0].open_type_features,
            vec!["vert=1"]
        );
        tiqian::with_debug_info!(
            assert_eq!(
                vertical.shaping.decisions[0]
                    .debug
                    .feature_evidence
                    .as_deref(),
                Some("vert=1")
            ),
            ()
        );
        assert!(
            vertical.shaping.glyph_runs[0]
                .glyphs
                .iter()
                .all(|glyph| glyph.id != 0)
        );
    }

    #[test]
    fn harfrust_glyph_clusters_stay_inside_the_layout_cluster() {
        let catalog = DemoFontCatalog::load().unwrap();
        let shaped = catalog.shape(&request("a😀b", FontRole::WesternText, TextStyle::default()));
        assert_eq!(shaped.shaping.clusters.len(), 1);
        assert_eq!(shaped.shaping.clusters[0].range, text_range(0, 3));
        assert!(
            shaped
                .shaping
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .all(|glyph| glyph.cluster_range == shaped.shaping.clusters[0].range)
        );
    }

    #[test]
    fn catalog_replaces_the_engine_stub_font_path() {
        use tiqian::api::ParagraphLayoutEngineBuilder;
        use tiqian::core::geometry::LayoutConstraints;
        use tiqian::core::text_model::{LayoutInput, TiqianTextContent};

        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
        let result = engine.layout(
            LayoutInput::builder(
                TiqianTextContent::new("中文（English）".into()),
                LayoutConstraints::with_defaults(160.0),
            )
            .build(),
        );

        assert!(
            result
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .all(|glyph| glyph.render_font_face.is_some() && glyph.id != 0)
        );
        assert!(
            result
                .layout
                .font_metrics
                .iter()
                .all(|metrics| metrics.source == FontMetricSource::RawTables)
        );
    }

    #[test]
    fn cjk_dashes_share_the_ideograph_vertical_center() {
        use tiqian::api::ParagraphLayoutEngineBuilder;
        use tiqian::core::geometry::LayoutConstraints;
        use tiqian::core::text_model::{LayoutInput, TiqianTextContent};

        for source in ["中—中", "中——中"] {
            let catalog = DemoFontCatalog::load().unwrap();
            let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
            let result = engine.layout(
                LayoutInput::builder(
                    TiqianTextContent::new(source.into()),
                    LayoutConstraints::with_defaults(320.0),
                )
                .text_style(
                    TextStyle::builder()
                        .font_families(vec!["Source Han Sans SC".to_owned()])
                        .font_size(16.0)
                        .build(),
                )
                .build(),
            );

            let ideograph = result
                .clusters
                .iter()
                .find(|cluster| cluster.text == "中")
                .unwrap();
            let dash = result
                .clusters
                .iter()
                .find(|cluster| cluster.text.as_str().contains('—'))
                .unwrap();
            let ideograph_glyph = result
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .find(|glyph| glyph.cluster_range == ideograph.range)
                .unwrap();
            let dash_glyph = result
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .find(|glyph| glyph.cluster_range == dash.range)
                .unwrap();
            let ideograph_bounds = ideograph_glyph.bounds.unwrap();
            let dash_bounds = dash_glyph.bounds.unwrap();
            let baseline = result
                .lines
                .iter()
                .find(|line| {
                    line.range.start() <= ideograph.range.start()
                        && ideograph.range.end() <= line.range.end()
                })
                .unwrap()
                .baseline;
            let ideograph_center = baseline
                + ideograph_glyph.y
                + (ideograph_bounds.top + ideograph_bounds.bottom) / 2.0;
            let dash_center =
                baseline + dash_glyph.y + (dash_bounds.top + dash_bounds.bottom) / 2.0;

            assert!(
                (dash_center - ideograph_center).abs() <= 1.0,
                "{source}: dash center={dash_center}, ideograph center={ideograph_center}"
            );
        }
    }

    #[test]
    fn font_face_replays_a_shaped_glyph_outline() {
        let catalog = DemoFontCatalog::load().unwrap();
        let shaped = catalog.shape(&request("中", FontRole::CjkText, TextStyle::default()));
        let glyph = &shaped.shaping.glyph_runs[0].glyphs[0];
        let mut scene = Scene::new();
        catalog
            .paint_glyph(
                &mut scene,
                Affine::IDENTITY,
                glyph.render_font_face.as_ref().unwrap(),
                glyph.id,
                16.0,
                12.0 + glyph.x,
                28.0 + glyph.y,
                AlphaColor::from_rgba8(0, 0, 0, 255),
            )
            .unwrap();
        assert_eq!(scene.encoding().resources.glyphs.len(), 1);
    }

    #[test]
    fn noto_color_emoji_shapes_and_replays_complex_sequences_in_color() {
        let catalog = DemoFontCatalog::load().unwrap();
        for emoji in ["👩🏽‍💻", "🇨🇳"] {
            let range = text_range(0, Text::from(emoji).scalar_len().value());
            let shaped = catalog.shape(&request(emoji, FontRole::Emoji, TextStyle::default()));
            assert_eq!(shaped.face.resource_id(), EMOJI_FONT_KEY);
            assert_eq!(shaped.shaping.clusters.len(), 1);
            assert_eq!(shaped.shaping.clusters[0].range, range);
            assert!(
                shaped.shaping.glyph_runs[0]
                    .glyphs
                    .iter()
                    .all(|glyph| glyph.id != 0)
            );

            let mut scene = Scene::new();
            for glyph in &shaped.shaping.glyph_runs[0].glyphs {
                catalog
                    .paint_glyph(
                        &mut scene,
                        Affine::IDENTITY,
                        glyph.render_font_face.as_ref().unwrap(),
                        glyph.id,
                        64.0,
                        20.0 + glyph.x,
                        84.0 + glyph.y,
                        AlphaColor::from_rgba8(0, 0, 0, 255),
                    )
                    .unwrap_or_else(|error| panic!("{emoji} color replay failed: {error}"));
            }
            assert!(!scene.encoding().draw_tags.is_empty());
        }
    }

    #[test]
    fn complex_emoji_layout_keeps_the_noto_face_and_source_range() {
        use tiqian::api::ParagraphLayoutEngineBuilder;
        use tiqian::core::geometry::LayoutConstraints;
        use tiqian::core::text_model::{LayoutInput, TiqianTextContent};

        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
        let result = engine.layout(
            LayoutInput::builder(
                TiqianTextContent::new("甲👩🏽‍💻乙".into()),
                LayoutConstraints::with_defaults(24.0),
            )
            .text_style(
                TextStyle::builder()
                    .font_families(vec!["Source Han Sans SC".to_owned()])
                    .build(),
            )
            .build(),
        );

        let emoji_range = text_range(1, 5);
        assert!(
            result
                .clusters
                .iter()
                .any(|cluster| cluster.range == emoji_range)
        );
        assert!(result.clusters.iter().all(|cluster| {
            cluster.range.end() <= emoji_range.start()
                || cluster.range.start() >= emoji_range.end()
                || cluster.range == emoji_range
        }));
        assert!(
            result
                .glyph_runs
                .iter()
                .filter(|run| run.range == emoji_range)
                .flat_map(|run| &run.glyphs)
                .all(|glyph| {
                    glyph
                        .render_font_face
                        .as_ref()
                        .is_some_and(|face| face.resource_id() == EMOJI_FONT_KEY)
                })
        );
    }
}
