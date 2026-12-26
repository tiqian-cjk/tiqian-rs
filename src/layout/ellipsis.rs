//! 行尾省略的候选边界与标记测量。原文边界用段落坐标，标记内部使用独立的局部坐标。

use super::cluster_role_resolution::cluster_role_ranges;
use super::contextual_dash_ellipsis_role_resolver::{
    ContextualDashEllipsisAwareFontRoleClassifier, ContextualDashEllipsisRoleResolver,
    next_strong_script_role,
};
use super::line_break_planning_stage::ParagraphLayoutPrep;
use super::line_breaker::{LineBreakerConfig, LineCandidate};
use super::paragraph_shaping_stage::{shape_text_segment, shaping_segments};
use super::progressive_break_decisions::ProgressiveBreakTier;
use super::punctuation_geometry_stage::mode_for_narrow;
use super::quote_pair_analyzer::with_contextual_quote_roles;
use crate::clreq::clreq_profile::AutoSpaceMode;
use crate::common::{Arc, HashMap};
use crate::core::east_asian_spacing::{EastAsianSpacingValue, unicode_east_asian_spacing};
use crate::core::geometry::{ScalarOffset, TextRange};
use crate::core::int_range::IntRange;
use crate::core::layout_model::{GlyphRun, SyntheticClusterKind};
use crate::core::source_interaction_boundaries::source_grapheme_boundaries;
use crate::core::text::Text;
use crate::core::text_model::{Ellipsis, TextSpan, TextStyle};
use crate::font::font_policy::{CjkFontRoleClassifier, FontRole, FontRoleContext};
use crate::linebreak::line_break::is_mandatory_break_code_point;
use crate::shaping::font_backend::FontBackend;
use crate::shaping::text_shaper::{ShapingResult, specific_script};
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};

/// 行内超宽与块方向截断使用不同的候选顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EllipsisDirection {
    Inline,
    Block,
}

/// 合成行尾。字形以标记左端和偏移后的行基线为原点，不占用原文坐标。
#[derive(Clone, Debug, PartialEq)]
pub struct LineEllipsisGeometry {
    pub direction: EllipsisDirection,
    /// 起点即截断位置。行内省略到原行末，块省略到段末。
    pub hidden_range: TextRange,
    /// 继承样式的原文位置；只剩标记时使用段落默认样式。
    pub style_source: Option<ScalarOffset>,
    pub font_size: f32,
    pub baseline_shift: f32,
    pub marker: MeasuredEllipsis,
    /// 正文与标记之间的自动间距，不属于标记字形或预留区。
    pub leading_gap: f32,
    /// 已计入预算的行尾预留量，不属于标记占用范围。
    pub offset: f32,
}

/// `end` 是保留前缀的排他末端。落在排版簇内部时，行调整阶段须重新塑造保留部分。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipsisCandidate {
    pub end: ScalarOffset,
    pub style_source: Option<ScalarOffset>,
    pub partial_cluster: Option<i32>,
    pub normal_break: bool,
    pub(crate) cluster_range: IntRange,
    left_role: Option<FontRole>,
}

/// 按候选优先级从行尾回退。整行追加和空前缀分别是块省略的首选和最终退路。
fn ellipsis_candidates(
    prep: &ParagraphLayoutPrep,
    line: &LineCandidate,
    config: &LineBreakerConfig,
    direction: EllipsisDirection,
    bases: &[(ScalarOffset, ScalarOffset)],
) -> Vec<EllipsisCandidate> {
    let block = direction == EllipsisDirection::Block;
    let start = line.source_range.start();
    let mut content_end = line.source_range.end();
    if !line.cluster_range.is_empty()
        && let Some(last) = prep
            .natural_clusters
            .get(line.cluster_range.last() as usize)
        && last.synthetic_kind == Some(SyntheticClusterKind::MandatoryBreak)
    {
        content_end = last.range.start();
    }
    let mut preferred = Vec::new();
    let mut fallback = Vec::new();
    let mut style_source = None;
    let mut left_role = None;
    let mut cluster_index = line.cluster_range.first();
    let mut cursor = start;
    let mut base_index = bases.partition_point(|&(from, _)| from < start);
    let boundaries = source_grapheme_boundaries(&prep.text, TextRange::new(start, content_end));
    for end in boundaries.into_iter().skip(1) {
        while cluster_index < line.cluster_range.last()
            && prep
                .natural_clusters
                .get(cluster_index as usize)
                .is_some_and(|c| c.range.end() < end)
        {
            cluster_index += 1;
        }
        let Some(cluster) = prep.natural_clusters.get(cluster_index as usize) else {
            break;
        };
        let inside = end < cluster.range.end();
        let object = cluster.synthetic_kind == Some(SyntheticClusterKind::InlineObject);
        // 折叠或悬挂的尾空白不能成为标记的样式来源，断点本身仍保留源坐标。
        let trimmed = prep.white_space_units.contains_key(&cluster.range)
            && config.measurement.as_ref().is_some_and(|measurement| {
                let prefix = IntRange::new(line.cluster_range.first(), cluster_index);
                !measurement.alignment_range(prefix).contains(cluster_index)
            });
        if !object && !trimmed && !cluster.display_text.is_empty() {
            for ch in prep.text.slice_offsets(cursor, end).chars() {
                left_role = next_strong_script_role(ch, left_role);
            }
            style_source = Some(end - 1);
        }
        cursor = end;
        while bases.get(base_index).is_some_and(|&(from, _)| from < end) {
            base_index += 1;
        }
        let protected = base_index > 0 && end < bases[base_index - 1].1;
        if protected || (inside && object) || (!block && end == content_end) {
            continue;
        }
        let right = cluster_index + 1;
        let normal_break = block
            && (end == content_end
                || (!inside
                    && !config.unbreakable_ranges.contains_boundary(right)
                    && !config.forbidden_line_end_clusters.contains(&cluster_index)
                    && !config
                        .forbidden_line_start_clusters
                        .as_ref()
                        .is_some_and(|set| set.contains(&right))
                    && prep
                        .base_groups
                        .emergency_only
                        .binary_search(&right)
                        .is_err()
                    && !config.hyphen_break_clusters.contains(&right)
                    && !config
                        .progressive_break_opportunities
                        .get(&right)
                        .is_some_and(|op| op.tier == ProgressiveBreakTier::Emergency)
                    && config
                        .measurement
                        .as_ref()
                        .is_none_or(|m| m.boundary_allowed(right))));
        let candidate = EllipsisCandidate {
            end,
            style_source,
            partial_cluster: inside.then_some(cluster_index),
            normal_break,
            cluster_range: IntRange::new(line.cluster_range.first(), cluster_index),
            left_role,
        };
        if normal_break {
            preferred.push(candidate);
        } else {
            fallback.push(candidate);
        }
    }
    fallback.reverse();
    let mut result = if preferred.is_empty() {
        fallback
    } else {
        preferred.reverse();
        preferred.extend(fallback);
        preferred
    };
    result.push(EllipsisCandidate {
        end: start,
        style_source: None,
        partial_cluster: None,
        normal_break: false,
        cluster_range: IntRange::EMPTY,
        left_role: None,
    });
    result
}

/// 按候选优先级搜索。正文簇已按样式切分，簇内只在左侧脚本一致时二分。
pub(crate) fn select_ellipsis_prefix<T>(
    candidates: &[EllipsisCandidate],
    mut probe: impl FnMut(&EllipsisCandidate) -> Option<T>,
) -> Option<T> {
    const EXACT_LIMIT: usize = 32;
    const RECHECK: usize = 4;
    for group in candidates
        .chunk_by(|a, b| a.partial_cluster == b.partial_cluster && a.left_role == b.left_role)
    {
        if group[0].partial_cluster.is_none() || group.len() <= EXACT_LIMIT {
            if let Some(found) = group.iter().find_map(&mut probe) {
                return Some(found);
            }
            continue;
        }
        if let Some(found) = probe(&group[0]) {
            return Some(found);
        }
        // 候选由长到短排列。保留已实测的可用结果，避免对入选前缀再次塑形。
        let (mut lo, mut hi) = (1, group.len());
        let mut best = None;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if let Some(found) = probe(&group[mid]) {
                hi = mid;
                best = Some(found);
            } else {
                lo = mid + 1;
            }
        }
        // 分界前一项已测过且放不下，复核更长的相邻前缀以处理局部非单调宽度。
        let start = hi.saturating_sub(RECHECK).max(1);
        if start < hi - 1
            && let Some(found) = group[start..hi - 1].iter().find_map(&mut probe)
        {
            return Some(found);
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// 字形的 x 相对标记起点，y 相对继承样式的基线；字形范围只索引标记文本。
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredEllipsis {
    /// 硬换行序列已替换为空格，字形范围只索引这份文本。
    pub text: Text,
    pub advance: f32,
    pub glyph_runs: Arc<[GlyphRun]>,
}

/// 同一段落、同一标记的候选共享测量。样式和左侧强脚本共同决定字形。
pub struct EllipsisMeasurement<'a> {
    prep: &'a ParagraphLayoutPrep,
    backend: &'a dyn FontBackend,
    text: Text,
    leading_edge: EastAsianSpacingValue,
    bases: Vec<(ScalarOffset, ScalarOffset)>,
    styles: Vec<(ScalarOffset, Option<usize>)>,
    cache: HashMap<ShapeKey<'a>, MeasuredEllipsis>,
}

#[derive(PartialEq, Eq, Hash)]
struct ShapeKey<'a> {
    families: &'a [String],
    locale: &'a str,
    size: u32,
    weight: i32,
    italic: bool,
    synthesis: crate::core::text_model::FontSynthesis,
    left_role: Option<FontRole>,
}

fn single_line_marker(text: &Text) -> Text {
    if !text
        .chars()
        .any(|ch| is_mandatory_break_code_point(ch as i32))
    {
        return text.clone();
    }
    let mut single = String::with_capacity(text.byte_len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
        }
        single.push(if is_mandatory_break_code_point(ch as i32) {
            ' '
        } else {
            ch
        });
    }
    Text::from(single)
}

/// 独立空段只可能在段落边界显示块标记，无需建立正文候选、样式索引或测量缓存。
pub(crate) fn empty_paragraph_ellipsis(
    prep: &ParagraphLayoutPrep,
    backend: &dyn FontBackend,
    limit: f32,
    height: f32,
) -> Option<LineEllipsisGeometry> {
    let marker = prep.input.paragraph_style.block_ellipsis.as_ref()?;
    let constraints = prep.input.constraints;
    let budget = limit - marker.offset;
    if constraints.max_lines() == 0
        || height > constraints.max_height()
        || !constraints.hides_continuation(1, height)
        || budget < 0.0
    {
        return None;
    }
    let style = &prep.input.text_style;
    let text = single_line_marker(&marker.text);
    let measured = shape_marker(prep, backend, &text, style, None);
    (measured.advance <= budget).then_some(LineEllipsisGeometry {
        direction: EllipsisDirection::Block,
        hidden_range: TextRange::new(ScalarOffset::ZERO, ScalarOffset::ZERO),
        style_source: None,
        font_size: style.font_size,
        baseline_shift: style.baseline_shift,
        marker: measured,
        leading_gap: 0.0,
        offset: marker.offset,
    })
}

impl<'a> EllipsisMeasurement<'a> {
    pub fn new(
        prep: &'a ParagraphLayoutPrep,
        backend: &'a dyn FontBackend,
        marker: &Ellipsis,
    ) -> Self {
        let text = single_line_marker(&marker.text);
        // 在一段中可能有多行需要省略。按起点维护最远的基文终点，兼容相交范围。
        let mut bases: Vec<_> = prep
            .input
            .ruby_spans
            .iter()
            .map(|span| (span.base_range.start(), span.base_range.end()))
            .collect();
        bases.sort_unstable();
        let mut farthest = ScalarOffset::ZERO;
        for (_, end) in &mut bases {
            farthest = farthest.max(*end);
            *end = farthest;
        }
        Self {
            prep,
            backend,
            leading_edge: unicode_east_asian_spacing::resolved_edges(
                &text,
                &prep.input.text_style.locale,
            )
            .leading,
            text,
            bases,
            styles: style_boundaries(&prep.input.content.spans),
            cache: HashMap::new(),
        }
    }

    /// 返回从最优到最末的候选，空前缀始终排在最后。
    pub fn candidates(
        &self,
        line: &LineCandidate,
        config: &LineBreakerConfig,
        direction: EllipsisDirection,
    ) -> Vec<EllipsisCandidate> {
        ellipsis_candidates(self.prep, line, config, direction, &self.bases)
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    /// 基线偏移和绘制层随候选位置读取，不改变后端的字形测量。
    pub fn style(&self, candidate: &EllipsisCandidate) -> &'a TextStyle {
        let index = candidate.style_source.and_then(|offset| {
            let end = self.styles.partition_point(|&(at, _)| at <= offset);
            end.checked_sub(1).and_then(|i| self.styles[i].1)
        });
        index.map_or(&self.prep.input.text_style, |i| {
            &self.prep.input.content.spans[i].style
        })
    }

    /// 标记与正文使用同一套宽窄字符间距策略。已裁掉的尾空白不作为相邻字符。
    pub(crate) fn leading_gap(&self, candidate: &EllipsisCandidate, last: i32) -> f32 {
        use EastAsianSpacingValue::{Narrow, Wide};
        let policy = self.prep.clreq_profile.auto_space;
        let narrow = match (
            self.prep.east_asian_spacing_edges[last as usize].trailing,
            self.leading_edge,
        ) {
            (Wide, Narrow) => self.text.chars().next(),
            (Narrow, Wide) => candidate
                .style_source
                .and_then(|i| self.prep.text.char_at_or_none(i)),
            _ => return 0.0,
        };
        if mode_for_narrow(narrow, policy).is_some_and(|mode| mode != AutoSpaceMode::Disabled) {
            policy.gap_em * self.prep.font_size
        } else {
            0.0
        }
    }

    /// 只接受完整标记。调用方传入扣除正文、边界间距与预留量后的空间。
    pub fn measure_if_fits(
        &mut self,
        candidate: &EllipsisCandidate,
        available: f32,
    ) -> Option<&MeasuredEllipsis> {
        if available < 0.0 {
            return None;
        }
        let marker = self.measure(candidate);
        (marker.advance <= available).then_some(marker)
    }

    pub fn measure(&mut self, candidate: &EllipsisCandidate) -> &MeasuredEllipsis {
        let style = self.style(candidate);
        let key = ShapeKey {
            families: &style.font_families,
            locale: &style.locale,
            size: style.font_size.to_bits(),
            weight: style.font_weight,
            italic: style.italic,
            synthesis: style.font_synthesis,
            left_role: candidate.left_role,
        };
        self.cache.entry(key).or_insert_with(|| {
            shape_marker(
                self.prep,
                self.backend,
                &self.text,
                style,
                candidate.left_role,
            )
        })
    }
}

/// 保持正文样式查找的后声明优先规则，避免每个候选都逆向扫描所有样式范围。
fn style_boundaries(spans: &[TextSpan]) -> Vec<(ScalarOffset, Option<usize>)> {
    let mut events = Vec::with_capacity(spans.len() * 2);
    for (index, span) in spans.iter().enumerate() {
        if !span.range.is_empty() {
            events.push((span.range.start(), true, index));
            events.push((span.range.end(), false, index));
        }
    }
    events.sort_unstable();
    let mut active = BTreeSet::new();
    let mut boundaries = Vec::with_capacity(events.len());
    for (at, start, index) in events {
        if start {
            active.insert(index);
        } else {
            active.remove(&index);
        }
        boundaries.push((at, active.last().copied()));
    }
    boundaries
}

/// 将各簇局部的字形位置换算到同一起点，返回这一段末端的笔位置。
pub(crate) fn position_ellipsis_segment(shaping: &mut ShapingResult, start: f32) -> f32 {
    let mut pen = start;
    let mut origins = HashMap::new();
    for cluster in &shaping.clusters {
        if shaping.clusters.len() > 1 {
            origins.insert(cluster.range, pen);
        }
        pen += cluster.advance;
    }
    if start != 0.0 || !origins.is_empty() {
        for run in &mut shaping.glyph_runs {
            for glyph in &mut run.glyphs {
                glyph.x += origins.get(&glyph.cluster_range).copied().unwrap_or(start);
            }
        }
    }
    pen
}

fn shape_marker(
    prep: &ParagraphLayoutPrep,
    backend: &dyn FontBackend,
    text: &Text,
    style: &TextStyle,
    left_role: Option<FontRole>,
) -> MeasuredEllipsis {
    if text.is_empty() {
        return MeasuredEllipsis {
            text: text.clone(),
            advance: 0.0,
            glyph_runs: Arc::default(),
        };
    }
    let mut advance = 0.0;
    let mut glyph_runs = Vec::new();
    let context = FontRoleContext::new(
        style.locale.clone(),
        Some(format!("{:?}", prep.clreq_profile.region)),
    );
    let quotes = with_contextual_quote_roles(&CjkFontRoleClassifier, text, &context);
    let marks = ContextualDashEllipsisRoleResolver.resolve(text, &context, left_role);
    let classifier = ContextualDashEllipsisAwareFontRoleClassifier::new(&quotes, &marks);
    for resolved in cluster_role_ranges(text, &classifier, &context, &prep.clreq_profile) {
        if resolved.zero_width_soft_break {
            continue;
        }
        for range in shaping_segments(resolved.role, resolved.range, text) {
            let mut append = |range| {
                let (mut shaped, _, _) = shape_text_segment(
                    backend,
                    text,
                    range,
                    style.clone(),
                    resolved.role,
                    &prep.punctuation_glyph_substitutor,
                );
                advance = position_ellipsis_segment(&mut shaped.shaping, advance);
                if glyph_runs.is_empty() {
                    glyph_runs = shaped.shaping.glyph_runs;
                } else {
                    glyph_runs.extend(shaped.shaping.glyph_runs);
                }
            };
            if resolved.role != FontRole::WesternText || text.slice(range).is_ascii() {
                append(range);
                continue;
            }
            // 不同脚本需要独立的字体请求，跨脚本边界仍须保留完整字素。
            let mut start = range.start();
            let mut previous = None;
            for pair in source_grapheme_boundaries(text, range).windows(2) {
                if let Some(script) = text
                    .slice_offsets(pair[0], pair[1])
                    .chars()
                    .find_map(specific_script)
                {
                    if previous.is_some_and(|last| last != script) {
                        append(TextRange::new(start, pair[0]));
                        start = pair[0];
                    }
                    previous = Some(script);
                }
            }
            append(TextRange::new(start, range.end()));
        }
    }
    MeasuredEllipsis {
        text: text.clone(),
        advance,
        glyph_runs: glyph_runs.into(),
    }
}
