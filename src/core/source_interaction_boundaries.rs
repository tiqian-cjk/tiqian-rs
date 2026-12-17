use alloc::{vec, vec::Vec};

use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{ExtendedPictographic, GraphemeClusterBreak as Gcb, IndicConjunctBreak as InCb},
};

use super::geometry::{ScalarOffset, TextRange};
use super::text::Text;

/// 交互偏移落在一个 source 字素内部时使用的方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceBoundaryBias {
    Backward,
    Forward,
    Nearest,
}

/// 将光标或选区偏移吸附到扩展字素簇边界，保留原文的标量坐标。
pub fn coerce_to_interaction_boundary(
    text: &Text,
    offset: ScalarOffset,
    range: TextRange,
    bias: SourceBoundaryBias,
) -> ScalarOffset {
    let text_length = text.scalar_len();
    let start = range.start().min(text_length);
    let end = range.end().min(text_length).max(start);
    let target = offset.min(end).max(start);
    if target == start || target == end {
        return target;
    }
    let boundaries = interaction_boundaries_in_range(text, start, end);
    if boundaries.binary_search(&target).is_ok() {
        return target;
    }
    let previous = *boundaries
        .iter()
        .rev()
        .find(|&&boundary| boundary < target)
        .expect("interaction boundaries must contain a preceding boundary");
    let next = *boundaries
        .iter()
        .find(|&&boundary| boundary > target)
        .expect("interaction boundaries must contain a following boundary");
    match bias {
        SourceBoundaryBias::Backward => previous,
        SourceBoundaryBias::Forward => next,
        SourceBoundaryBias::Nearest => {
            if target - previous < next - target {
                previous
            } else {
                next
            }
        }
    }
}

pub fn interaction_boundaries(text: &Text, range: TextRange) -> Vec<ScalarOffset> {
    let text_length = text.scalar_len();
    let start = range.start().min(text_length);
    let end = range.end().min(text_length).max(start);
    interaction_boundaries_in_range(text, start, end)
}

/// 布局和交互共用原文的扩展字素簇边界。
pub fn source_grapheme_boundaries(text: &Text, range: TextRange) -> Vec<ScalarOffset> {
    interaction_boundaries(text, range)
}

/// 按 Unicode 18 UAX #29 的规则顺序扫描，范围两端视作独立文本的首尾。
fn interaction_boundaries_in_range(
    text: &Text,
    start: ScalarOffset,
    end: ScalarOffset,
) -> Vec<ScalarOffset> {
    let mut out = vec![start];
    if start == end {
        return out;
    }
    let breaks = CodePointMapData::<Gcb>::new();
    let conjuncts = CodePointMapData::<InCb>::new();
    let pictographs = CodePointSetData::new::<ExtendedPictographic>();
    let mut previous = Gcb::Control;
    let mut linker_open = false;
    let mut pictographic_run = false;
    let mut pictographic_joiner = false;
    let mut odd_ri = false;

    for (offset, ch) in text.slice_text(TextRange::new(start, end)).scalar_indices() {
        let current = breaks.get(ch);
        let conjunct = conjuncts.get(ch);
        let pictographic = pictographs.contains(ch);
        let boundary = match (previous, current) {
            (Gcb::CR, Gcb::LF) => false,
            (Gcb::Control | Gcb::CR | Gcb::LF, _) | (_, Gcb::Control | Gcb::CR | Gcb::LF) => true,
            (Gcb::L, Gcb::L | Gcb::V | Gcb::LV | Gcb::LVT)
            | (Gcb::LV | Gcb::V, Gcb::V | Gcb::T)
            | (Gcb::LVT | Gcb::T, Gcb::T) => false,
            (_, Gcb::Extend | Gcb::ZWJ | Gcb::SpacingMark) | (Gcb::Prepend, _) => false,
            _ if linker_open && conjunct == InCb::Consonant => false,
            _ if pictographic_joiner && pictographic => false,
            (_, Gcb::RegionalIndicator) if odd_ri => false,
            _ => true,
        };
        if boundary && offset != ScalarOffset::ZERO {
            out.push(start + offset.value());
        }

        // GB9c、GB11、GB12/13 只需保留截至当前字符的后缀状态。
        linker_open = conjunct == InCb::Linker || (linker_open && conjunct == InCb::Extend);
        pictographic_joiner = pictographic_run && current == Gcb::ZWJ;
        pictographic_run = pictographic || (pictographic_run && current == Gcb::Extend);
        odd_ri = current == Gcb::RegionalIndicator && !odd_ri;
        previous = current;
    }
    out.push(end);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geometry::scalar_offset;
    use alloc::{vec, vec::Vec};

    fn boundaries(text: &str) -> Vec<ScalarOffset> {
        let text = Text::from(text);
        source_grapheme_boundaries(&text, TextRange::new(ScalarOffset::ZERO, text.scalar_len()))
    }

    #[test]
    fn modifiers_extend_any_base_but_zwj_joins_only_pictographs() {
        assert_eq!(vec![ScalarOffset::ZERO, scalar_offset(4)], boundaries("👩🏽‍💻"));
        assert_eq!(
            vec![ScalarOffset::ZERO, scalar_offset(2)],
            boundaries("中🏽")
        );
        assert_eq!(
            vec![ScalarOffset::ZERO, scalar_offset(2), scalar_offset(3)],
            boundaries("👩‍中")
        );
        assert_eq!(
            vec![ScalarOffset::ZERO, scalar_offset(2), scalar_offset(3)],
            boundaries("中‍👩")
        );
    }
}
