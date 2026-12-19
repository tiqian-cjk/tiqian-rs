// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/ProgressiveBreakDecisions.kt

use crate::common::{Arc, HashMap, HashSet};
use alloc::vec::Vec;

use super::super::core::geometry::TextRange;
use super::super::core::int_range::IntRange;
use super::super::core::layout_model::{Cluster, LineEndReason};
use super::line_measurement::LineMeasurement;

/// 一个 progressive technical span 内的有序 fallback tier。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProgressiveBreakTier {
    Whitespace,
    Structural,
    Syllable,
    WholeToken,
    Emergency,
}
impl ProgressiveBreakTier {
    pub fn priority(self) -> i32 {
        match self {
            Self::Whitespace => 0,
            Self::Structural => 1,
            Self::Syllable => 2,
            Self::WholeToken => 3,
            Self::Emergency => 4,
        }
    }
}

/// 一个 [`LineBreakSpan`](super::super::core::text_model::LineBreakSpan) 暴露的 cluster boundary。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressiveBreakOpportunity {
    pub tier: ProgressiveBreakTier,
    pub span_range: TextRange,
    /// 此 boundary 之前 source whitespace 所拥有的有界正 glue。
    pub preceding_whitespace_stretch_capacity: f32,
}
impl ProgressiveBreakOpportunity {
    pub fn new(tier: ProgressiveBreakTier, span_range: TextRange) -> Self {
        Self {
            tier,
            span_range,
            preceding_whitespace_stretch_capacity: 0.0,
        }
    }
    pub fn with_preceding_whitespace_stretch_capacity(
        tier: ProgressiveBreakTier,
        span_range: TextRange,
        preceding_whitespace_stretch_capacity: f32,
    ) -> Self {
        Self {
            tier,
            span_range,
            preceding_whitespace_stretch_capacity,
        }
    }
}

/** `ProgressiveTechnicalBreakSelection`：overflow 位于一个技术 span 内时，选择最佳可用 tier 中最靠右的 fitting boundary。 */
#[allow(clippy::too_many_arguments)]
pub fn decide_progressive_break(
    line_start: i32,
    overflow_at: i32,
    opportunities: &HashMap<i32, ProgressiveBreakOpportunity>,
    adjusted_clusters: Option<&[Cluster]>,
    line_limit: f32,
    cjk_inter_char_boundaries: &HashSet<i32>,
    max_cjk_stretch_per_gap: f32,
    sino_western_boundaries: &HashSet<i32>,
    sino_western_stretch_cap: f32,
    measurement: Option<&LineMeasurement>,
) -> i32 {
    let Some(active) = opportunities.get(&overflow_at) else {
        return overflow_at;
    };
    progressive_break_selection_for_line(
        line_start,
        overflow_at,
        *active,
        opportunities,
        adjusted_clusters,
        line_limit,
        cjk_inter_char_boundaries,
        max_cjk_stretch_per_gap,
        sino_western_boundaries,
        sino_western_stretch_cap,
        measurement,
    )
    .1
}

pub const PROGRESSIVE_TECHNICAL_VISIBLE_STRETCH_FRACTION: f32 = 0.0;

#[allow(clippy::too_many_arguments)]
pub fn progressive_candidate_allowed(
    line_start: i32,
    raw_greedy: i32,
    candidate_end: i32,
    opportunities: &HashMap<i32, ProgressiveBreakOpportunity>,
    adjusted_clusters: Option<&[Cluster]>,
    line_limit: f32,
    cjk_inter_char_boundaries: &HashSet<i32>,
    max_cjk_stretch_per_gap: f32,
    sino_western_boundaries: &HashSet<i32>,
    sino_western_stretch_cap: f32,
    measurement: Option<&LineMeasurement>,
) -> bool {
    let Some(active) = opportunities.get(&raw_greedy) else {
        return true;
    };
    let Some(candidate) = opportunities.get(&candidate_end) else {
        let Some(clusters) = adjusted_clusters else {
            return true;
        };
        let Some(cluster) = clusters.get(candidate_end as usize) else {
            return true;
        };
        return cluster.range.start() <= active.span_range.start()
            || cluster.range.start() >= active.span_range.end();
    };
    if candidate.span_range != active.span_range {
        return true;
    }
    if candidate_end > raw_greedy {
        return candidate.tier.priority() <= active.tier.priority();
    }
    // `ProgressiveTechnicalRightmostTierBoundary`：一旦在线内断开技术 span，lookahead/DP 必须重放
    // tier policy 选中的唯一 boundary，不能为平滑下一行而选择同 tier 的更早 boundary。
    candidate_end
        == decide_progressive_break(
            line_start,
            raw_greedy,
            opportunities,
            adjusted_clusters,
            line_limit,
            cjk_inter_char_boundaries,
            max_cjk_stretch_per_gap,
            sino_western_boundaries,
            sino_western_stretch_cap,
            measurement,
        )
}

#[allow(clippy::too_many_arguments)]
fn progressive_break_selection_for_line(
    line_start: i32,
    overflow_at: i32,
    active: ProgressiveBreakOpportunity,
    opportunities: &HashMap<i32, ProgressiveBreakOpportunity>,
    adjusted_clusters: Option<&[Cluster]>,
    line_limit: f32,
    cjk_inter_char_boundaries: &HashSet<i32>,
    max_cjk_stretch_per_gap: f32,
    sino_western_boundaries: &HashSet<i32>,
    sino_western_stretch_cap: f32,
    measurement: Option<&LineMeasurement>,
) -> (i32, i32) {
    let mut rightmost_boundaries = [None; 5];
    for index in (line_start + 1)..=overflow_at {
        if let Some(opportunity) = opportunities.get(&index)
            && opportunity.span_range == active.span_range
            && measurement.is_none_or(|measurement| measurement.boundary_allowed(index))
        {
            rightmost_boundaries[opportunity.tier.priority() as usize] = Some(index);
        }
    }
    let Some(first_priority) = rightmost_boundaries.iter().position(Option::is_some) else {
        return (active.tier.priority(), overflow_at);
    };
    let Some(clusters) = adjusted_clusters else {
        return (
            first_priority as i32,
            rightmost_boundaries[first_priority].unwrap(),
        );
    };
    if !line_limit.is_finite() || !max_cjk_stretch_per_gap.is_finite() {
        return (
            first_priority as i32,
            rightmost_boundaries[first_priority].unwrap(),
        );
    }
    let progressive_stretch_limit =
        max_cjk_stretch_per_gap * PROGRESSIVE_TECHNICAL_VISIBLE_STRETCH_FRACTION;
    let mut fitting_boundaries = rightmost_boundaries;
    if let Some(measurement) = measurement {
        for boundary in &mut fitting_boundaries {
            if let Some(index) = *boundary
                && measurement
                    .measure(
                        IntRange::new(line_start, index - 1),
                        LineEndReason::AutoWrap,
                        line_limit,
                        &[],
                    )
                    .adjusted
                    > line_limit
            {
                *boundary = None;
            }
        }
    }
    if fitting_boundaries.iter().all(Option::is_none) {
        fitting_boundaries = rightmost_boundaries;
    }
    let mut least_loose_priority = first_priority as i32;
    let mut least_loose_density = f32::INFINITY;
    let mut least_loose_boundary = fitting_boundaries[first_priority]
        .or_else(|| fitting_boundaries.iter().flatten().next().copied())
        .unwrap_or_else(|| rightmost_boundaries[first_priority].unwrap());
    for (priority, boundary) in fitting_boundaries.iter().copied().enumerate() {
        let Some(boundary) = boundary else {
            continue;
        };
        let density = progressive_candidate_stretch_density(
            line_start,
            boundary,
            opportunities,
            clusters,
            line_limit,
            cjk_inter_char_boundaries,
            sino_western_boundaries,
            sino_western_stretch_cap,
            measurement,
        );
        if density < least_loose_density {
            least_loose_density = density;
            least_loose_priority = priority as i32;
            least_loose_boundary = boundary;
        }
        if density <= progressive_stretch_limit {
            return (priority as i32, boundary);
        }
    }
    if fitting_boundaries[ProgressiveBreakTier::Emergency.priority() as usize]
        .is_some_and(|boundary| boundary >= least_loose_boundary)
    {
        (
            ProgressiveBreakTier::Emergency.priority(),
            fitting_boundaries[ProgressiveBreakTier::Emergency.priority() as usize].unwrap(),
        )
    } else {
        (least_loose_priority, least_loose_boundary)
    }
}

#[allow(clippy::too_many_arguments)]
fn progressive_candidate_stretch_density(
    line_start: i32,
    boundary: i32,
    opportunities: &HashMap<i32, ProgressiveBreakOpportunity>,
    adjusted_clusters: &[Cluster],
    line_limit: f32,
    cjk_inter_char_boundaries: &HashSet<i32>,
    sino_western_boundaries: &HashSet<i32>,
    sino_western_stretch_cap: f32,
    measurement: Option<&LineMeasurement>,
) -> f32 {
    let active_span = opportunities
        .get(&boundary)
        .map(|opportunity| opportunity.span_range);
    // 按候选行的空白策略计价；不可生效的空白与对应间隙不参与容量估算。
    let (
        width,
        technical_whitespace_capacity,
        sino_western_gap_count,
        terminal_technical_source_units,
    ) = if let Some(measurement) = measurement {
        let range = IntRange::new(line_start, boundary - 1);
        let width = measurement
            .measure(range, LineEndReason::AutoWrap, line_limit, &[])
            .adjusted;
        let (capacity, sino, _, units) = measurement.progressive_stats(range, active_span);
        (width, capacity, sino as f32, units)
    } else {
        let mut width = 0.0;
        let mut technical_whitespace_capacity = 0.0;
        let mut sino_western_gap_count = 0.0;
        let mut terminal_technical_source_units = 0;
        for index in line_start..boundary {
            let cluster = &adjusted_clusters[index as usize];
            width += cluster.advance;
            if index > line_start {
                if let Some(opportunity) = opportunities.get(&index)
                    && opportunity.tier == ProgressiveBreakTier::Whitespace
                {
                    technical_whitespace_capacity +=
                        opportunity.preceding_whitespace_stretch_capacity;
                }
                if sino_western_boundaries.contains(&index) {
                    sino_western_gap_count += 1.0;
                }
            }
            if active_span.is_some_and(|span| {
                cluster.range.start() >= span.start()
                    && cluster.range.end() <= span.end()
                    && !cluster.text.chars().any(char::is_whitespace)
            }) {
                terminal_technical_source_units += cluster.text.scalar_len().value();
            }
        }
        (
            width,
            technical_whitespace_capacity,
            sino_western_gap_count,
            terminal_technical_source_units,
        )
    };
    let deficit = (line_limit - width).max(0.0);
    let cjk_deficit = (deficit
        - technical_whitespace_capacity
        - sino_western_gap_count * sino_western_stretch_cap)
        .max(0.0);
    // `TerminalTechnicalTrackingDensityEstimate`：技术 prefix 到达行末时，最终可用的 tracking 是其自身
    // scalar source-unit gap，而不是无关的 CJK body gap。当前技术分段面向 Latin/ASCII，scalar 与其 grapheme cut 一致。
    let terminal_technical_gap_count = (terminal_technical_source_units - 1).max(0);
    if terminal_technical_gap_count > 0 {
        return cjk_deficit / terminal_technical_gap_count as f32;
    }
    let cjk_gap_count = if let Some(measurement) = measurement {
        measurement
            .progressive_stats(IntRange::new(line_start, boundary - 1), active_span)
            .2 as usize
    } else {
        ((line_start + 1)..boundary)
            .filter(|candidate| cjk_inter_char_boundaries.contains(candidate))
            .count()
    };
    if cjk_gap_count == 0 {
        cjk_deficit
    } else {
        cjk_deficit / cjk_gap_count as f32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn decide_hyphen_break(
    line_start: i32,
    overflow_at: i32,
    adjusted_clusters: &[Cluster],
    line_limit: f32,
    hyphen_break_clusters: &HashSet<i32>,
    cjk_inter_char_boundaries: &HashSet<i32>,
    max_cjk_stretch_per_gap: f32,
    sino_western_boundaries: &HashSet<i32>,
    sino_western_stretch_cap: f32,
    measurement: Option<&LineMeasurement>,
) -> i32 {
    if !hyphen_break_clusters.contains(&overflow_at) {
        return overflow_at;
    }
    let mut whole_word_end = overflow_at;
    while whole_word_end > line_start && hyphen_break_clusters.contains(&whole_word_end) {
        whole_word_end -= 1;
    }
    if whole_word_end <= line_start {
        return overflow_at;
    }
    let range = IntRange::new(line_start, whole_word_end - 1);
    let (width, sino_western) = if let Some(measurement) = measurement {
        let width = measurement
            .measure(range, LineEndReason::AutoWrap, line_limit, &[])
            .adjusted;
        let (_, sino, _, _) = measurement.progressive_stats(range, None);
        (width, sino as f32)
    } else {
        let mut width = 0.0;
        let mut sino_western = 0.0;
        for index in line_start..whole_word_end {
            width += adjusted_clusters[index as usize].advance;
            if index > line_start && sino_western_boundaries.contains(&index) {
                sino_western += 1.0;
            }
        }
        (width, sino_western)
    };
    let deficit = line_limit - width;
    if deficit <= 0.0 {
        return whole_word_end;
    }
    let cjk_deficit = (deficit - sino_western * sino_western_stretch_cap).max(0.0);
    if cjk_deficit <= 0.0 {
        return whole_word_end;
    }
    let gaps = if let Some(measurement) = measurement {
        measurement.progressive_stats(range, None).2 as usize
    } else {
        ((line_start + 1)..whole_word_end)
            .filter(|index| cjk_inter_char_boundaries.contains(index))
            .count()
    };
    if gaps == 0 || cjk_deficit / gaps as f32 > max_cjk_stretch_per_gap {
        overflow_at
    } else {
        whole_word_end
    }
}

pub fn adjust_break_for_line_end(
    break_at: i32,
    line_start: i32,
    forbidden_line_end_clusters: &HashSet<i32>,
    ranges: &UnbreakableRanges,
) -> i32 {
    let mut boundary = break_at;
    while boundary - 1 > line_start && forbidden_line_end_clusters.contains(&(boundary - 1)) {
        boundary = adjust_break_for_unbreakables(boundary - 1, line_start, ranges);
    }
    boundary
}

pub fn line_limit(max_width: f32, first_line_indent: f32, line_start_cluster: i32) -> f32 {
    if line_start_cluster == 0 {
        max_width - first_line_indent
    } else {
        max_width
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShrinkOpportunity {
    pub cluster_index: i32,
    pub tier: i32,
    pub capacity: f32,
    pub channel: ShrinkChannel,
    pub line_end_only: bool,
}
impl ShrinkOpportunity {
    pub fn new(cluster_index: i32, tier: i32, capacity: f32, channel: ShrinkChannel) -> Self {
        Self {
            cluster_index,
            tier,
            capacity,
            channel,
            line_end_only: false,
        }
    }
    pub fn with_line_end_only(
        cluster_index: i32,
        tier: i32,
        capacity: f32,
        channel: ShrinkChannel,
        line_end_only: bool,
    ) -> Self {
        Self {
            cluster_index,
            tier,
            capacity,
            channel,
            line_end_only,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShrinkChannel {
    TrailingGlue,
    LeadingGlue,
    LeadingAndTrailingGlue,
    RawAdvance,
}

#[derive(Debug, Default)]
pub(crate) struct BaseGroups {
    pub ranges: Vec<IntRange>,
    pub before_mandatory: HashSet<i32>,
    pub before_spaces: HashSet<i32>,
}

/// 项目规则保留原始查询优先级，Unicode 基础区间按起点有序且互不重叠。
#[derive(Clone, Debug, Default)]
pub struct UnbreakableRanges {
    base: Arc<BaseGroups>,
    ranges: Vec<IntRange>,
    project: Vec<IntRange>,
}

impl UnbreakableRanges {
    pub fn new(ranges: Vec<IntRange>) -> Self {
        Self::with_base(ranges, Arc::default())
    }

    pub(crate) fn with_base(ranges: Vec<IntRange>, base: Arc<BaseGroups>) -> Self {
        let mut project = ranges.clone();
        project.sort_unstable_by_key(|range| range.first());
        project.retain(|range| range.first() < range.last());
        project.dedup_by(|next, prev| {
            if next.first() > prev.last() {
                return false;
            }
            *prev = IntRange::new(prev.first(), prev.last().max(next.last()));
            true
        });
        Self {
            base,
            ranges,
            project,
        }
    }

    pub fn contains_boundary(&self, candidate: i32) -> bool {
        self.across(candidate).is_some()
    }

    fn across(&self, candidate: i32) -> Option<IntRange> {
        Self::lookup(&self.project, candidate)
            .or_else(|| Self::lookup(&self.base.ranges, candidate))
    }

    fn lookup(ranges: &[IntRange], candidate: i32) -> Option<IntRange> {
        let end = ranges.partition_point(|range| range.first() < candidate);
        end.checked_sub(1)
            .map(|i| ranges[i])
            .filter(|range| candidate <= range.last())
    }

    /// 两层保护区间可能交错，持续扩展到第一个合法边界。强制换行尾部由行修复单独处理。
    pub(crate) fn group_end(&self, mut end: i32, line_end: i32) -> Option<i32> {
        while end <= line_end {
            if self.base.before_mandatory.contains(&(end + 1)) {
                return Some(end);
            }
            let Some(group) = self.across(end + 1) else {
                return Some(end);
            };
            end = group.last();
        }
        None
    }

    pub(crate) fn allows_hang_after(&self, index: i32, attachments: &[IntRange]) -> bool {
        let next = index + 1;
        !self.contains_boundary(next)
            || self.base.before_mandatory.contains(&next)
            || attachments.iter().any(|run| {
                (run.first() <= index && index < run.last())
                    || (index == run.last()
                        && self.base.before_spaces.contains(&next)
                        && Self::lookup(&self.project, next).is_none())
            })
    }

    pub fn containing_or_null(&self, candidate: i32) -> Option<IntRange> {
        self.ranges
            .iter()
            .copied()
            .find(|range| candidate > range.first() && candidate <= range.last())
            .or_else(|| Self::lookup(&self.base.ranges, candidate))
    }

    pub fn containing_from_closed_start_or_null(&self, index: i32) -> Option<IntRange> {
        self.containing_or_null(index.checked_add(1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn repair_and_retreat_follow_overlapping_groups() {
        let base = BaseGroups {
            ranges: vec![IntRange::new(3, 5)],
            ..Default::default()
        };
        let ranges = UnbreakableRanges::with_base(
            vec![IntRange::new(5, 6), IntRange::new(4, 5)],
            Arc::new(base),
        );
        assert_eq!(adjust_break_for_unbreakables(6, 0, &ranges), 3);
        assert_eq!(adjust_break_for_unbreakables(6, 3, &ranges), 4);
        assert_eq!(ranges.group_end(3, 5), None);
        assert_eq!(ranges.group_end(3, 6), Some(6));
        assert!(!ranges.allows_hang_after(3, &[]));
        assert_eq!(
            adjust_break_for_line_end(7, 0, &[6].into_iter().collect(), &ranges),
            3
        );
    }

    #[test]
    fn hanging_exception_requires_attachment_or_mandatory_suffix() {
        let mut base = BaseGroups::default();
        base.ranges.push(IntRange::new(1, 4));
        base.before_spaces.insert(3);
        base.before_mandatory.insert(4);
        let ranges = UnbreakableRanges::with_base(Vec::new(), Arc::new(base));
        assert!(!ranges.allows_hang_after(1, &[IntRange::new(0, 1)]));
        assert!(ranges.allows_hang_after(1, &[IntRange::new(1, 2)]));
        assert!(ranges.allows_hang_after(2, &[IntRange::new(1, 2)]));
        assert!(ranges.allows_hang_after(3, &[]));
        assert_eq!(ranges.group_end(3, 4), Some(3));
    }
}

pub fn adjust_break_for_unbreakables(
    break_at: i32,
    line_start: i32,
    unbreakable_ranges: &UnbreakableRanges,
) -> i32 {
    let mut candidate = break_at;
    loop {
        let Some(containing) = unbreakable_ranges.across(candidate) else {
            return candidate;
        };
        let first = containing.first();
        if first <= line_start {
            // 整组超宽时先放宽基础约束，尽量避免让右括号等标点落在行首。
            return UnbreakableRanges::lookup(&unbreakable_ranges.project, break_at)
                .filter(|group| group.first() > line_start)
                .map_or(break_at, |group| group.first());
        }
        candidate = first;
    }
}
