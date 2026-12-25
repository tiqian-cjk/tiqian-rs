use super::line_optimization::PushInAllocation;
use super::progressive_break_decisions::{
    ProgressiveBreakOpportunity, ProgressiveBreakTier, ShrinkOpportunity,
};
use super::white_space::{
    LineWhiteSpaceAction, LineWhiteSpaceAdjustment, WhiteSpaceAction, WhiteSpaceKind,
    WhiteSpaceUnit,
};
use crate::common::HashSet;
use crate::common::{HashMap, floor};
use crate::core::geometry::TextRange;
use crate::core::int_range::IntRange;
use crate::core::layout_model::{AutoSpaceDecisionInfo, AutoSpaceSide, Cluster, LineEndReason};
use crate::core::text_model::{TextWrapMode, WhiteSpaceMode};
use alloc::{vec, vec::Vec};

const FLAG_SPACE: u8 = 1 << 0;
const FLAG_HIDDEN: u8 = 1 << 1;
const FLAG_HARD: u8 = 1 << 2;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ClusterMeasureEntry {
    leading_gap: f32,
    trailing_gap: f32,
    source_start: crate::core::geometry::ScalarOffset,
    source_end: crate::core::geometry::ScalarOffset,
    flags: u8,
}

impl ClusterMeasureEntry {
    #[inline]
    fn is_space(self) -> bool {
        (self.flags & FLAG_SPACE) != 0
    }
    #[inline]
    fn is_hidden(self) -> bool {
        (self.flags & FLAG_HIDDEN) != 0
    }
    #[inline]
    fn is_hard(self) -> bool {
        (self.flags & FLAG_HARD) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PrefixMeasureEntry {
    natural: f32,
    adjusted: f32,
    run_start: usize,
    run_end: usize,
    next_visible: usize,
    previous_visible: usize,
    tab_prefix: usize,
    technical_capacity: f32,
    sino_count: i32,
    cjk_count: i32,
    gap_count: i32,
    source_units: i32,
}

/// 段落共享的候选测量索引。普通区间用前缀差，位置相关区间只访问其中的 Tab。
#[derive(Clone, Debug, PartialEq)]
pub struct LineMeasurement {
    pub mode: WhiteSpaceMode,
    pub wrap: TextWrapMode,
    pub block_indent: f32,
    pub first_line_indent: f32,
    pub interval: f32,
    clusters: Vec<ClusterMeasureEntry>,
    prefixes: Vec<PrefixMeasureEntry>,
    tabs: Vec<(usize, f32)>,
}

#[derive(Clone, Copy, Debug)]
pub struct MeasuredLine {
    pub natural: f32,
    pub adjusted: f32,
}

impl LineMeasurement {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        natural: &[Cluster],
        adjusted: &[Cluster],
        units: &HashMap<TextRange, WhiteSpaceUnit>,
        decisions: &[AutoSpaceDecisionInfo],
        mode: WhiteSpaceMode,
        wrap: TextWrapMode,
        interval: f32,
        tab_minimums: &HashMap<i32, f32>,
        block_indent: f32,
        first_line_indent: f32,
    ) -> Self {
        let count = adjusted.len();
        let mut clusters: Vec<ClusterMeasureEntry> = adjusted
            .iter()
            .map(|cluster| ClusterMeasureEntry {
                leading_gap: 0.0,
                trailing_gap: 0.0,
                source_start: cluster.range.start(),
                source_end: cluster.range.end(),
                flags: 0,
            })
            .collect();
        let mut prefixes = vec![
            PrefixMeasureEntry {
                natural: 0.0,
                adjusted: 0.0,
                run_start: 0,
                run_end: count,
                next_visible: count,
                previous_visible: count,
                tab_prefix: 0,
                technical_capacity: 0.0,
                sino_count: 0,
                cjk_count: 0,
                gap_count: 0,
                source_units: 0,
            };
            count + 1
        ];
        let mut tabs = Vec::new();
        if !decisions.is_empty() && count > 0 {
            for decision in decisions {
                let target = decision.cluster_range;
                let pos = adjusted.partition_point(|c| c.range.start() < target.start());
                let mut matched = None;
                let mut cursor = pos;
                while cursor < count && adjusted[cursor].range.start() == target.start() {
                    if adjusted[cursor].range == target {
                        matched = Some(cursor);
                    }
                    cursor += 1;
                }
                if let Some(i) = matched {
                    match decision.side {
                        AutoSpaceSide::Leading => {
                            clusters[i].leading_gap += (-decision.total_reduction).max(0.0)
                        }
                        AutoSpaceSide::Trailing => {
                            clusters[i].trailing_gap += (-decision.total_reduction).max(0.0)
                        }
                        AutoSpaceSide::Gap => {
                            clusters[i].leading_gap = adjusted[i].advance;
                            clusters[i].trailing_gap = adjusted[i].advance;
                        }
                    }
                }
            }
        }
        let has_units = !units.is_empty();
        for (i, cluster) in adjusted.iter().enumerate() {
            prefixes[i + 1].natural = prefixes[i].natural + natural[i].advance;
            prefixes[i + 1].adjusted = prefixes[i].adjusted + cluster.advance;
            let mut flags = 0u8;
            if has_units && let Some(unit) = units.get(&cluster.range) {
                let hidden = matches!(
                    unit.action,
                    WhiteSpaceAction::Collapse | WhiteSpaceAction::Remove
                );
                let space = !hidden
                    && (unit.action == WhiteSpaceAction::ToSpace
                        || matches!(unit.kind, WhiteSpaceKind::Space | WhiteSpaceKind::Tab));
                let hard = !space && !hidden;
                if hidden {
                    flags |= FLAG_HIDDEN;
                }
                if space {
                    flags |= FLAG_SPACE;
                }
                if hard {
                    flags |= FLAG_HARD;
                }
                if unit.kind == WhiteSpaceKind::Tab && unit.action == WhiteSpaceAction::Preserve {
                    tabs.push((i, tab_minimums.get(&(i as i32)).copied().unwrap_or(0.0)));
                }
            }
            clusters[i].flags = flags;
            prefixes[i + 1].run_start = if flags != 0 {
                prefixes[i].run_start
            } else {
                i + 1
            };
            prefixes[i + 1].previous_visible = if (flags & (FLAG_HIDDEN | FLAG_HARD)) != 0 {
                prefixes[i].previous_visible
            } else {
                i
            };
            prefixes[i + 1].tab_prefix = tabs.len();
        }
        for i in (0..count).rev() {
            let flags = clusters[i].flags;
            prefixes[i].run_end = if flags != 0 {
                prefixes[i + 1].run_end
            } else {
                i
            };
            prefixes[i].next_visible = if (flags & (FLAG_HIDDEN | FLAG_HARD)) != 0 {
                prefixes[i + 1].next_visible
            } else {
                i
            };
        }
        Self {
            mode,
            wrap,
            block_indent,
            first_line_indent,
            interval,
            clusters,
            prefixes,
            tabs,
        }
    }

    pub fn has_tabs(&self, range: IntRange) -> bool {
        self.prefixes[range.last() as usize + 1].tab_prefix
            > self.prefixes[range.first() as usize].tab_prefix
    }

    /// 两端对齐只分配给行内有效内容，软断尾空白保留占位但不成为拉伸机会。
    pub fn alignment_range(&self, range: IntRange) -> IntRange {
        if range.is_empty() {
            return range;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let first = if collapse { head } else { start };
        let last = if collapse
            || (self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap)
        {
            tail.max(first)
        } else {
            end
        };
        IntRange::new(first as i32, last as i32 - 1)
    }

    /// 技术断行成本与普通候选共用空白有效范围，前缀数据仅在规划入口构造一次。
    pub fn with_progressive(
        mut self,
        clusters: &[Cluster],
        opportunities: &HashMap<i32, ProgressiveBreakOpportunity>,
        cjk: &HashSet<i32>,
        sino: &HashSet<i32>,
    ) -> Self {
        for entry in &mut self.prefixes {
            entry.technical_capacity = 0.0;
            entry.sino_count = 0;
            entry.cjk_count = 0;
            entry.gap_count = 0;
        }
        for (&boundary, opportunity) in opportunities {
            if boundary > 0
                && boundary as usize <= clusters.len()
                && opportunity.tier == ProgressiveBreakTier::Whitespace
            {
                self.prefixes[boundary as usize].technical_capacity =
                    opportunity.preceding_whitespace_stretch_capacity;
            }
        }
        for &index in sino {
            if index >= 0 && (index as usize) < clusters.len() {
                let entry = &mut self.prefixes[index as usize + 1];
                entry.sino_count = 1;
                entry.gap_count = 1;
            }
        }
        for &index in cjk {
            if index >= 0 && (index as usize) < clusters.len() {
                let entry = &mut self.prefixes[index as usize + 1];
                entry.cjk_count = 1;
                entry.gap_count = 1;
            }
        }
        for (i, cluster) in clusters.iter().enumerate() {
            let prev = self.prefixes[i];
            let next = &mut self.prefixes[i + 1];
            next.technical_capacity += prev.technical_capacity;
            next.sino_count += prev.sino_count;
            next.cjk_count += prev.cjk_count;
            next.gap_count += prev.gap_count;
            next.source_units = prev.source_units
                + if cluster.text.chars().any(char::is_whitespace) {
                    0
                } else {
                    cluster.text.scalar_len().value()
                };
        }
        self
    }

    pub fn effective_gap_count(&self, range: IntRange) -> i32 {
        if range.is_empty() {
            return 0;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let first = if collapse { head } else { start };
        let last = if collapse
            || (self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap)
        {
            tail.max(first)
        } else {
            end
        };
        self.prefixes[last].gap_count - self.prefixes[(first + 1).min(last)].gap_count
    }

    pub fn progressive_stats(
        &self,
        range: IntRange,
        span: Option<TextRange>,
    ) -> (f32, i32, i32, i32) {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let first = if collapse { head } else { start };
        let last = if collapse
            || (self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap)
        {
            tail.max(first)
        } else {
            end
        };
        let gap_first = (first + 1).min(last);
        let capacity_end = last.saturating_sub(1).max(first);
        let units = span.map_or(0, |span| {
            let left = start.max(
                self.clusters
                    .partition_point(|entry| entry.source_start < span.start()),
            );
            let right = end.min(
                self.clusters
                    .partition_point(|entry| entry.source_end <= span.end()),
            );
            if left < right {
                self.prefixes[right].source_units - self.prefixes[left].source_units
            } else {
                0
            }
        });
        (
            self.prefixes[capacity_end].technical_capacity
                - self.prefixes[first].technical_capacity,
            self.prefixes[last].sino_count - self.prefixes[gap_first].sino_count,
            self.prefixes[last].cjk_count - self.prefixes[gap_first].cjk_count,
            units,
        )
    }

    pub fn shrink_is_effective(&self, range: IntRange, _reason: LineEndReason, index: i32) -> bool {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let index = index as usize;
        if index < start
            || index >= end
            || self.clusters[index].is_hidden()
            || self.clusters[index].is_hard()
        {
            return false;
        }
        let advance = self.prefixes[index + 1].adjusted - self.prefixes[index].adjusted;
        if (self.prefixes[start].next_visible == index
            && self.clusters[index].leading_gap >= advance)
            || (self.prefixes[end].previous_visible == index
                && self.clusters[index].trailing_gap >= advance)
        {
            return false;
        }
        let (head, tail) = self.edges(start, end);
        if matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        ) {
            return index >= head && index < tail;
        }
        // 软断尾空白全悬挂；硬断与段末只悬挂溢出，但二者可容纳的条件均为正文宽度不超过行限。
        // 收缩非负尾空白不改变此条件，因此筛选机会无需区分行末原因。
        !(self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap && index >= tail)
    }

    /// 软断点吸收隐藏 source；保留模式中的空白串仅在串尾断开。
    pub fn boundary_allowed(&self, end: i32) -> bool {
        let end = end as usize;
        if end == self.clusters.len() {
            return true;
        }
        if self.wrap == TextWrapMode::NoWrap
            || self.clusters[end].is_hidden()
            || self.clusters[end].is_hard()
        {
            return false;
        }
        !(self.mode == WhiteSpaceMode::Preserve
            && end > 0
            && (self.clusters[end - 1].is_space() || self.clusters[end - 1].is_hidden())
            && self.clusters[end].is_space())
    }

    pub fn next_boundary(&self, end: i32, segment_end: i32) -> i32 {
        let mut end = end;
        while end < segment_end && !self.boundary_allowed(end) {
            end += 1;
        }
        end
    }

    fn indent(&self, start: usize) -> f32 {
        self.block_indent
            + if start == 0 {
                self.first_line_indent
            } else {
                0.0
            }
    }

    /// 按半个当前字体 0 字宽阈值最多额外跳一站。
    pub fn tab_advance(&self, pen: f32, minimum: f32) -> f32 {
        if self.interval <= 0.0 {
            return 0.0;
        }
        let mut distance = (floor(pen / self.interval) + 1.0) * self.interval - pen;
        if distance < minimum {
            distance += self.interval;
        }
        distance
    }

    /// Tab 可吸收的拉伸预算上界，按当前行 Tab 数计算。
    pub fn justification_tab_budget(&self, range: IntRange) -> f32 {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        self.tabs[self.prefixes[start].tab_prefix..self.prefixes[end].tab_prefix]
            .iter()
            .map(|_| self.interval * 2.0)
            .sum()
    }

    /// 用实际占位和拉伸分配试算最终 stop；分配索引仅在此选定行内建立。
    pub fn justified_width(&self, range: IntRange, clusters: &[Cluster], deltas: &[f32]) -> f32 {
        if range.is_empty() {
            return 0.0;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let mut tab = self.prefixes[start].tab_prefix;
        let end_tab = self.prefixes[end].tab_prefix;
        let mut pen = self.indent(start);
        for index in start..end {
            if tab < end_tab && self.tabs[tab].0 == index {
                pen += self.tab_advance(pen, self.tabs[tab].1);
                tab += 1;
            } else {
                pen += clusters[index].advance + deltas[index - start];
            }
        }
        pen - self.indent(start)
    }

    /// 最终行只扫描自身 cluster，Tab 网格不随对齐 inset 移动。
    pub fn resolve_final_tabs(&self, range: IntRange, clusters: &mut [Cluster]) {
        if range.is_empty() || !self.has_tabs(range) {
            return;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let mut tab = self.prefixes[start].tab_prefix;
        let end_tab = self.prefixes[end].tab_prefix;
        let mut pen = self.indent(start);
        for (offset, cluster) in clusters[start..end].iter_mut().enumerate() {
            let index = start + offset;
            if tab < end_tab && self.tabs[tab].0 == index {
                cluster.advance = self.tab_advance(pen, self.tabs[tab].1);
                tab += 1;
            }
            pen += cluster.advance;
        }
    }

    /// 仅基于 cluster advance 切片计算尾空白悬挂，避免为此保留整份 `Vec<Cluster>`。
    pub(crate) fn final_hanging_advance_from_advances(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        advances: &[f32],
    ) -> f32 {
        if range.is_empty()
            || self.mode != WhiteSpaceMode::Preserve
            || self.wrap != TextWrapMode::Wrap
        {
            return 0.0;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let tail = self.prefixes[end].run_start.max(start);
        let trailing: f32 = advances[tail..end].iter().copied().sum();
        if reason == LineEndReason::AutoWrap {
            trailing
        } else {
            let width: f32 = advances[start..end].iter().copied().sum();
            (width - limit).max(0.0).min(trailing)
        }
    }

    /// 最终占位仅扣除实际尾空白的悬挂部分；标点悬挂由行框另行扣除。
    pub fn final_hanging_advance(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        clusters: &[Cluster],
    ) -> f32 {
        if range.is_empty()
            || self.mode != WhiteSpaceMode::Preserve
            || self.wrap != TextWrapMode::Wrap
        {
            return 0.0;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let tail = self.prefixes[end].run_start.max(start);
        let trailing: f32 = clusters[tail..end]
            .iter()
            .map(|cluster| cluster.advance)
            .sum();
        if reason == LineEndReason::AutoWrap {
            trailing
        } else {
            let width: f32 = clusters[start..end]
                .iter()
                .map(|cluster| cluster.advance)
                .sum();
            (width - limit).max(0.0).min(trailing)
        }
    }

    /// 从最终占位生成完整尾悬挂记录，包含 Tab 重解析后新增的悬挂部分。
    pub fn final_hanging_adjustments(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        clusters: &[Cluster],
    ) -> Vec<LineWhiteSpaceAdjustment> {
        let mut hanging = self.final_hanging_advance(range, reason, limit, clusters);
        let mut records = Vec::new();
        if hanging <= 0.0 || range.is_empty() {
            return records;
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        for index in (self.prefixes[end].run_start.max(start)..end).rev() {
            if !self.clusters[index].is_space() || hanging <= 0.0 {
                continue;
            }
            let occupied_advance = clusters[index].advance;
            let hanging_advance = hanging.min(occupied_advance);
            hanging -= hanging_advance;
            records.push(LineWhiteSpaceAdjustment {
                cluster_index: index as i32,
                action: if reason == LineEndReason::AutoWrap {
                    LineWhiteSpaceAction::HangEnd
                } else {
                    LineWhiteSpaceAction::ConditionallyHangEnd
                },
                occupied_advance,
                hanging_advance,
            });
        }
        records
    }

    fn width(
        &self,
        start: usize,
        end: usize,
        natural: bool,
        allocations: &[PushInAllocation],
    ) -> f32 {
        let prefix_val = |idx: usize| {
            if natural {
                self.prefixes[idx].natural
            } else {
                self.prefixes[idx].adjusted
            }
        };
        let mut cursor = start;
        let first = self.prefixes[start].next_visible;
        let mut width = if !natural && first < end {
            -self.clusters[first].leading_gap
        } else {
            0.0
        };
        let mut allocation_cursor = 0;
        let first_tab = self.prefixes[start].tab_prefix;
        for &(tab, minimum) in &self.tabs[first_tab..] {
            if tab >= end {
                break;
            }
            width += prefix_val(tab) - prefix_val(cursor);
            while allocation_cursor < allocations.len()
                && allocations[allocation_cursor].cluster_index < tab as i32
            {
                let allocation = allocations[allocation_cursor];
                if allocation.cluster_index >= cursor as i32 {
                    width -= allocation.shrink;
                }
                allocation_cursor += 1;
            }
            width += self.tab_advance(self.indent(start) + width, minimum);
            cursor = tab + 1;
        }
        width += prefix_val(end) - prefix_val(cursor);
        for allocation in &allocations[allocation_cursor..] {
            if allocation.cluster_index >= cursor as i32 && allocation.cluster_index < end as i32 {
                width -= allocation.shrink;
            }
        }
        width
    }

    fn edges(&self, start: usize, end: usize) -> (usize, usize) {
        (
            self.prefixes[start].run_end.min(end),
            self.prefixes[end].run_start.max(start),
        )
    }

    /// 每个 tier 内用同一个容量比例；跨 Tab 时斜率归零，并记录下一次跳站事件。
    fn profile_width(
        &self,
        start: usize,
        end: usize,
        profile: &[(usize, f32, f32)],
        factor: f32,
    ) -> (f32, f32, f32) {
        let prefix_at = |index: usize| {
            let count = profile.partition_point(|entry| entry.0 < index);
            if count == 0 {
                (0.0, 0.0)
            } else {
                (profile[count - 1].1, profile[count - 1].2)
            }
        };
        let mut cursor = start;
        let first = self.prefixes[start].next_visible;
        let mut width = if first < end {
            -self.clusters[first].leading_gap
        } else {
            0.0
        };
        let mut slope = 0.0;
        let mut next_event = f32::INFINITY;
        let first_tab = self.prefixes[start].tab_prefix;
        for &(tab, minimum) in &self.tabs[first_tab..] {
            if tab >= end {
                break;
            }
            let before = prefix_at(cursor);
            let after = prefix_at(tab);
            width += self.prefixes[tab].adjusted
                - self.prefixes[cursor].adjusted
                - (after.0 - before.0)
                - factor * (after.1 - before.1);
            slope -= after.1 - before.1;
            if self.interval > 0.0 {
                let pen = self.indent(start) + width;
                if slope < 0.0 {
                    let floor = floor(pen / self.interval) * self.interval;
                    let minimum_threshold = floor + self.interval - minimum;
                    for threshold in [
                        floor,
                        if minimum_threshold >= floor {
                            minimum_threshold
                        } else {
                            floor
                        },
                    ] {
                        let distance = (pen - threshold) / -slope;
                        if distance > 0.0 {
                            next_event = next_event.min(factor + distance);
                        } else if distance == 0.0 {
                            // 跨过整站点时取足以改变 pen 的最小比例步长，避免逐 ULP 空转。
                            let pen_step = (f32::from_bits(pen.abs().to_bits() + 1) - pen.abs())
                                .max(f32::MIN_POSITIVE);
                            next_event = next_event.min(factor + pen_step / -slope);
                        }
                    }
                }
                width += self.tab_advance(pen, minimum);
                slope = 0.0;
            }
            cursor = tab + 1;
        }
        let before = prefix_at(cursor);
        let after = prefix_at(end);
        width += self.prefixes[end].adjusted
            - self.prefixes[cursor].adjusted
            - (after.0 - before.0)
            - factor * (after.1 - before.1);
        slope -= after.1 - before.1;
        (width, slope, next_event)
    }

    /// 跳站函数在阈值处不单调；依次访问事件区间，在区间内按线性斜率求解。
    pub fn compression(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        opportunities: &[ShrinkOpportunity],
    ) -> Option<Vec<PushInAllocation>> {
        if self.adjusted_width(range, reason, limit, &[]) <= limit {
            return Some(Vec::new());
        }
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let measured_start = if collapse { head } else { start };
        // 条件悬挂后可容纳当且仅当正文可容纳；求解正文后仍用完整行及真实原因复测。
        let measured_end = if collapse
            || (self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap)
        {
            tail.max(measured_start)
        } else {
            end
        };
        // 自动间距是否位于行末由完整有效行决定，正文后的保留空白会阻止其成为行边间距。
        let edge_end = if collapse { measured_end } else { end };
        let last = self.prefixes[edge_end].previous_visible;
        let edge_gap = if last < edge_end {
            self.clusters[last].trailing_gap
        } else {
            0.0
        };
        let mut tiers: smallvec::SmallVec<[_; 4]> =
            opportunities.iter().map(|opp| opp.tier).collect();
        tiers.sort_unstable();
        tiers.dedup();
        let mut fixed = vec![0.0; opportunities.len()];
        let mut entries = Vec::with_capacity(opportunities.len());
        for tier in tiers {
            entries.clear();
            entries.extend(opportunities.iter().enumerate().map(|(i, opp)| {
                (
                    opp.cluster_index as usize,
                    fixed[i],
                    if opp.tier == tier { opp.capacity } else { 0.0 },
                )
            }));
            entries.sort_by_key(|entry| entry.0);
            let mut fixed_sum = 0.0;
            let mut slope_sum = 0.0;
            for entry in &mut entries {
                fixed_sum += entry.1;
                slope_sum += entry.2;
                entry.1 = fixed_sum;
                entry.2 = slope_sum;
            }
            let mut factor = 0.0f32;
            loop {
                let (width, slope, event) =
                    self.profile_width(measured_start, measured_end, &entries, factor);
                let width = width - edge_gap;
                if width <= limit + 0.00001 {
                    let mut allocations: Vec<_> = opportunities
                        .iter()
                        .enumerate()
                        .filter_map(|(i, opp)| {
                            let shrink = fixed[i]
                                + if opp.tier == tier {
                                    factor * opp.capacity
                                } else {
                                    0.0
                                };
                            (shrink > 0.0).then_some(PushInAllocation {
                                cluster_index: opp.cluster_index,
                                shrink,
                                available_capacity: opp.capacity,
                                channel: opp.channel,
                            })
                        })
                        .collect();
                    allocations.sort_by_key(|allocation| allocation.cluster_index);
                    if self.adjusted_width(range, reason, limit, &allocations) <= limit {
                        return Some(allocations);
                    }
                }
                let next = event.min(1.0);
                if slope < 0.0 {
                    let root = factor + (width - limit) / -slope;
                    if root <= next && root > factor {
                        factor = root;
                        continue;
                    }
                }
                if next >= 1.0 {
                    if factor < 1.0 {
                        factor = 1.0;
                        continue;
                    }
                    break;
                }
                // 同时检查阈值本身与其右侧，保留严格小于阈值的 CSS 跳站条件。
                factor = if next > factor {
                    next
                } else {
                    f32::from_bits(factor.to_bits() + 1)
                };
                if factor > 1.0 {
                    break;
                }
            }
            for (i, opp) in opportunities.iter().enumerate() {
                if opp.tier == tier {
                    fixed[i] = opp.capacity;
                }
            }
        }
        None
    }

    pub fn measure(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        allocations: &[PushInAllocation],
    ) -> MeasuredLine {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let natural = self.width(start, end, true, &[]);
        MeasuredLine {
            natural,
            adjusted: self.adjusted_width(range, reason, limit, allocations),
        }
    }

    /// 标记前的保留空白参与对齐，只有折叠模式继续裁掉边缘空白。
    pub(crate) fn ellipsis_body_range(&self, range: IntRange) -> IntRange {
        if self.mode == WhiteSpaceMode::Preserve {
            range
        } else {
            self.alignment_range(range)
        }
    }

    /// 标记前的保留空白占用行宽，不能再按软断点悬挂。重塑的末簇单独计宽，
    /// 避免把它前面的空白当作行尾，或把原簇的间距扣到新簇上。
    pub(crate) fn measure_ellipsis_prefix(
        &self,
        range: IntRange,
        partial: Option<&mut Cluster>,
    ) -> MeasuredLine {
        if range.is_empty() {
            return MeasuredLine {
                natural: 0.0,
                adjusted: 0.0,
            };
        }
        let Some(cluster) = partial else {
            return self.measure(range, LineEndReason::ParagraphEnd, f32::INFINITY, &[]);
        };
        let start = range.first() as usize;
        let last = range.last() as usize;
        let head = if matches!(self.mode, WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks) {
            self.prefixes[start].run_end.min(last)
        } else {
            start
        };
        // 末簇重塑只替换字形，保留它与前一个可见簇之间已经确定的间距。
        if self.prefixes[head].next_visible < last {
            let gap = self.clusters[last].leading_gap;
            cluster.advance += gap;
            cluster.leading_layout_advance += gap;
        }
        MeasuredLine {
            natural: self.width(start, last, true, &[]) + cluster.advance,
            adjusted: self.width(head, last, false, &[]) + cluster.advance,
        }
    }

    /// 候选探测只计算调整后宽度。
    pub(crate) fn adjusted_width(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        allocations: &[PushInAllocation],
    ) -> f32 {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let mut adjusted = if collapse {
            self.width(head, tail.max(head), false, allocations)
        } else {
            self.width(start, end, false, allocations)
        };
        let last = self.prefixes[if collapse { tail.max(head) } else { end }].previous_visible;
        if last < end && last >= start {
            adjusted -= self.clusters[last].trailing_gap.min(adjusted.max(0.0));
        }
        if self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap {
            let trailing = self.width(start, end, false, allocations)
                - self.width(start, tail, false, allocations);
            adjusted -= if reason == LineEndReason::AutoWrap {
                trailing
            } else {
                (adjusted - limit).max(0.0).min(trailing)
            };
        }
        adjusted.max(0.0)
    }

    /// 只在选定行上生成供下一阶段消费的逐空白记录。
    pub fn adjustments(
        &self,
        range: IntRange,
        reason: LineEndReason,
        limit: f32,
        allocations: &[PushInAllocation],
    ) -> Vec<LineWhiteSpaceAdjustment> {
        let start = range.first() as usize;
        let end = range.last() as usize + 1;
        let (head, tail) = self.edges(start, end);
        let mut result = Vec::new();
        let mut cursor = start;
        let first = self.prefixes[start].next_visible;
        let mut pen = self.indent(start)
            - if first < end {
                self.clusters[first].leading_gap
            } else {
                0.0
            };
        let mut allocation_cursor = 0;
        for &(tab, minimum) in &self.tabs[self.prefixes[start].tab_prefix..] {
            if tab >= end {
                break;
            }
            pen += self.prefixes[tab].adjusted - self.prefixes[cursor].adjusted;
            while allocation_cursor < allocations.len()
                && allocations[allocation_cursor].cluster_index < tab as i32
            {
                if allocations[allocation_cursor].cluster_index >= cursor as i32 {
                    pen -= allocations[allocation_cursor].shrink;
                }
                allocation_cursor += 1;
            }
            let advance = self.tab_advance(pen, minimum);
            result.push(LineWhiteSpaceAdjustment {
                cluster_index: tab as i32,
                action: LineWhiteSpaceAction::ResolveTab,
                occupied_advance: advance,
                hanging_advance: 0.0,
            });
            pen += advance;
            cursor = tab + 1;
        }
        let collapse = matches!(
            self.mode,
            WhiteSpaceMode::Collapse | WhiteSpaceMode::PreserveBreaks
        );
        let mut hanging =
            if self.mode == WhiteSpaceMode::Preserve && self.wrap == TextWrapMode::Wrap {
                let total = self.width(start, end, false, allocations);
                let trailing = total - self.width(start, tail, false, allocations);
                if reason == LineEndReason::AutoWrap {
                    trailing
                } else {
                    (total - limit).max(0.0).min(trailing)
                }
            } else {
                0.0
            };
        let mut tab_record = result.len();
        let mut allocation_record = allocations.len();
        // 只访问行边空白，纯空白行不重复遍历。
        let head_end = if collapse { head } else { start };
        let tail_start = tail.max(head_end);
        for i in (start..head_end).chain(tail_start..end).rev() {
            if collapse && (i < head || i >= tail) && self.clusters[i].is_space() {
                result.push(LineWhiteSpaceAdjustment {
                    cluster_index: i as i32,
                    action: if i < head {
                        LineWhiteSpaceAction::RemoveStart
                    } else {
                        LineWhiteSpaceAction::RemoveEnd
                    },
                    occupied_advance: 0.0,
                    hanging_advance: 0.0,
                });
            } else if i >= tail && self.clusters[i].is_space() && hanging > 0.0 {
                while tab_record > 0 && result[tab_record - 1].cluster_index > i as i32 {
                    tab_record -= 1;
                }
                while allocation_record > 0
                    && allocations[allocation_record - 1].cluster_index > i as i32
                {
                    allocation_record -= 1;
                }
                let mut shrink = 0.0;
                while allocation_record > 0
                    && allocations[allocation_record - 1].cluster_index == i as i32
                {
                    allocation_record -= 1;
                    shrink += allocations[allocation_record].shrink;
                }
                let occupied = if tab_record > 0 && result[tab_record - 1].cluster_index == i as i32
                {
                    result[tab_record - 1].occupied_advance
                } else {
                    self.prefixes[i + 1].adjusted - self.prefixes[i].adjusted - shrink
                };
                let amount = hanging.min(occupied);
                hanging -= amount;
                result.push(LineWhiteSpaceAdjustment {
                    cluster_index: i as i32,
                    action: if reason == LineEndReason::AutoWrap {
                        LineWhiteSpaceAction::HangEnd
                    } else {
                        LineWhiteSpaceAction::ConditionallyHangEnd
                    },
                    occupied_advance: occupied,
                    hanging_advance: amount,
                });
            }
        }
        let first = self.prefixes[if collapse { head } else { start }].next_visible;
        let last = self.prefixes[if collapse { tail.max(head) } else { end }].previous_visible;
        if first < end && self.clusters[first].leading_gap > 0.0 {
            result.push(LineWhiteSpaceAdjustment {
                cluster_index: first as i32,
                action: LineWhiteSpaceAction::RemoveAutoSpaceStart,
                occupied_advance: self.clusters[first].leading_gap,
                hanging_advance: 0.0,
            });
        }
        if last >= start && last < end && self.clusters[last].trailing_gap > 0.0 {
            let amount = if first == last {
                (self.prefixes[last + 1].adjusted
                    - self.prefixes[last].adjusted
                    - self.clusters[last].leading_gap)
                    .max(0.0)
                    .min(self.clusters[last].trailing_gap)
            } else {
                self.clusters[last].trailing_gap
            };
            if amount > 0.0 {
                result.push(LineWhiteSpaceAdjustment {
                    cluster_index: last as i32,
                    action: LineWhiteSpaceAction::RemoveAutoSpaceEnd,
                    occupied_advance: amount,
                    hanging_advance: 0.0,
                });
            }
        }
        result
    }
}
