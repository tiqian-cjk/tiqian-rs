use alloc::{vec, vec::Vec};

use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{
        ExtendedPictographic, GraphemeClusterBreak as Gcb, Ideographic, IndicConjunctBreak as InCb,
    },
};

use super::geometry::{ScalarOffset, TextRange};
use super::text::Text;
use super::unicode_word_character::unicode_word_character;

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

/// 纯文本层的交互边界与选词分类缓存。
///
/// 索引一次性缓存全文的扩展字素簇边界、每个字素单元所属的选词范围，以及行内对象范围。
/// 不需要 `LayoutResult` 即可构建，可用于删除、边界判断和词移动。
#[derive(Clone, Debug)]
pub struct TextInteractionIndex {
    text_length: ScalarOffset,
    boundaries: Vec<ScalarOffset>,
    word_ranges: Vec<TextRange>,
    inline_objects: Vec<TextRange>,
    unit_boundaries: Option<Vec<ScalarOffset>>,
    unit_kinds: Vec<InteractionWordKind>,
}

impl TextInteractionIndex {
    pub fn new(text: &Text) -> Self {
        Self::with_inline_objects(text, &[])
    }

    pub fn with_inline_objects(text: &Text, inline_objects: &[TextRange]) -> Self {
        let text_length = text.scalar_len();
        let boundaries =
            interaction_boundaries(text, TextRange::new(ScalarOffset::ZERO, text_length));
        let (word_ranges, uax_kinds) = build_word_ranges(text, &boundaries);
        let (unit_boundaries, unit_kinds) = if inline_objects.is_empty() {
            (None, uax_kinds)
        } else {
            let merged = merge_inline_object_boundaries(&boundaries, inline_objects, text_length);
            let kinds = merged
                .windows(2)
                .map(|unit| {
                    if inline_objects
                        .iter()
                        .any(|object| object.start() <= unit[0] && unit[1] <= object.end())
                    {
                        InteractionWordKind::Single
                    } else {
                        interaction_word_kind(text, unit[0])
                    }
                })
                .collect();
            (Some(merged), kinds)
        };
        Self {
            text_length,
            boundaries,
            word_ranges,
            inline_objects: inline_objects.to_vec(),
            unit_boundaries,
            unit_kinds,
        }
    }

    pub fn text_length(&self) -> ScalarOffset {
        self.text_length
    }

    pub fn boundaries(&self) -> &[ScalarOffset] {
        &self.boundaries
    }

    /// 光标移动与删除使用的交互单元边界；行内对象作为单个不可分割单元。
    pub fn unit_boundaries(&self) -> &[ScalarOffset] {
        self.unit_boundaries.as_deref().unwrap_or(&self.boundaries)
    }

    /// 与 [`Self::unit_boundaries`] 一一对应的词单元分类。
    pub fn unit_kinds(&self) -> &[InteractionWordKind] {
        &self.unit_kinds
    }

    pub fn inline_objects(&self) -> &[TextRange] {
        &self.inline_objects
    }

    /// 光标向右移动一个词单元后的边界（跳过连续空白）。
    pub fn next_word_offset(&self, offset: ScalarOffset) -> ScalarOffset {
        let offset = offset.min(self.text_length);
        let boundaries = self.unit_boundaries();
        let kinds = self.unit_kinds();
        if boundaries.len() < 2 {
            return offset;
        }
        let count = boundaries.partition_point(|&boundary| boundary <= offset);
        if count >= boundaries.len() {
            return offset;
        }
        let mut unit = count - 1;
        while unit < kinds.len() && kinds[unit] == InteractionWordKind::Whitespace {
            unit += 1;
        }
        if unit >= kinds.len() {
            return *boundaries.last().unwrap_or(&offset);
        }
        if kinds[unit] == InteractionWordKind::Word {
            while unit < kinds.len() && kinds[unit] == InteractionWordKind::Word {
                unit += 1;
            }
        } else {
            unit += 1;
        }
        boundaries[unit]
    }

    /// 光标向左移动一个词单元后的边界（跳过连续空白）。
    pub fn previous_word_offset(&self, offset: ScalarOffset) -> ScalarOffset {
        let offset = offset.min(self.text_length);
        let boundaries = self.unit_boundaries();
        let kinds = self.unit_kinds();
        if boundaries.len() < 2 {
            return offset;
        }
        let count = boundaries.partition_point(|&boundary| boundary < offset);
        if count == 0 {
            return offset;
        }
        let mut unit = count - 1;
        while kinds[unit] == InteractionWordKind::Whitespace {
            if unit == 0 {
                return ScalarOffset::ZERO;
            }
            unit -= 1;
        }
        if kinds[unit] == InteractionWordKind::Word {
            while unit > 0 && kinds[unit - 1] == InteractionWordKind::Word {
                unit -= 1;
            }
        }
        boundaries[unit]
    }

    pub fn coerce_offset(&self, offset: ScalarOffset, bias: SourceBoundaryBias) -> ScalarOffset {
        let clamped = offset.min(self.text_length);
        if let Some(inline_object) = self
            .inline_objects
            .iter()
            .find(|inline_object| clamped > inline_object.start() && clamped < inline_object.end())
        {
            return match bias {
                SourceBoundaryBias::Backward => inline_object.start(),
                SourceBoundaryBias::Forward => inline_object.end(),
                SourceBoundaryBias::Nearest => {
                    if clamped - inline_object.start() < inline_object.end() - clamped {
                        inline_object.start()
                    } else {
                        inline_object.end()
                    }
                }
            };
        }
        if clamped == ScalarOffset::ZERO || clamped == self.text_length {
            return clamped;
        }
        match self.boundaries.binary_search(&clamped) {
            Ok(_) => clamped,
            Err(index) => {
                let previous = self.boundaries[index - 1];
                let next = self.boundaries[index];
                match bias {
                    SourceBoundaryBias::Backward => previous,
                    SourceBoundaryBias::Forward => next,
                    SourceBoundaryBias::Nearest => {
                        if clamped - previous < next - clamped {
                            previous
                        } else {
                            next
                        }
                    }
                }
            }
        }
    }

    pub fn word_range(&self, offset: ScalarOffset) -> TextRange {
        if self.boundaries.len() < 2 {
            return TextRange::new(ScalarOffset::ZERO, ScalarOffset::ZERO);
        }
        let clamped = offset.min(self.text_length);
        if let Some(inline_object) = self
            .inline_objects
            .iter()
            .find(|inline_object| clamped >= inline_object.start() && clamped < inline_object.end())
        {
            return *inline_object;
        }
        let exact_index = self.boundaries.binary_search(&clamped);
        let unit_index = if clamped == self.text_length {
            self.boundaries.len() - 2
        } else if let Ok(index) = exact_index {
            index
        } else {
            exact_index.unwrap_err().saturating_sub(1)
        };
        self.word_ranges
            .get(unit_index)
            .copied()
            .unwrap_or_else(|| TextRange::new(ScalarOffset::ZERO, ScalarOffset::ZERO))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionWordKind {
    Word,
    Whitespace,
    Single,
}

fn build_word_ranges(
    text: &Text,
    boundaries: &[ScalarOffset],
) -> (Vec<TextRange>, Vec<InteractionWordKind>) {
    let unit_count = boundaries.len().saturating_sub(1);
    if unit_count == 0 {
        return (Vec::new(), Vec::new());
    }
    let kinds: Vec<_> = (0..unit_count)
        .map(|index| interaction_word_kind(text, boundaries[index]))
        .collect();
    let mut ranges = Vec::with_capacity(unit_count);
    let mut index = 0;
    while index < unit_count {
        let kind = kinds[index];
        if kind == InteractionWordKind::Single {
            ranges.push(TextRange::new(boundaries[index], boundaries[index + 1]));
            index += 1;
            continue;
        }
        let first = index;
        while index < unit_count && kinds[index] == kind {
            index += 1;
        }
        let range = TextRange::new(boundaries[first], boundaries[index]);
        for _ in first..index {
            ranges.push(range);
        }
    }
    (ranges, kinds)
}

fn merge_inline_object_boundaries(
    boundaries: &[ScalarOffset],
    inline_objects: &[TextRange],
    text_length: ScalarOffset,
) -> Vec<ScalarOffset> {
    let mut merged = boundaries.to_vec();
    for object in inline_objects {
        let start = object.start().min(text_length);
        let end = object.end().min(text_length);
        if start >= end {
            continue;
        }
        merged.retain(|&boundary| !(boundary > start && boundary < end));
        merged.push(start);
        merged.push(end);
    }
    merged.sort();
    merged.dedup();
    merged
}

fn interaction_word_kind(text: &Text, start: ScalarOffset) -> InteractionWordKind {
    let Some(code_point) = text.code_point_at_or_none(start) else {
        return InteractionWordKind::Single;
    };
    if SELECTION_MANDATORY_BREAKS.contains(&code_point) {
        return InteractionWordKind::Single;
    }
    let Some(character) = char::from_u32(code_point as u32) else {
        return InteractionWordKind::Single;
    };
    if character.is_whitespace() {
        return InteractionWordKind::Whitespace;
    }
    if CodePointSetData::new::<Ideographic>().contains(character) {
        return InteractionWordKind::Single;
    }
    if unicode_word_character::contains(character) || SELECTION_WORD_CONNECTORS.contains(&character)
    {
        return InteractionWordKind::Word;
    }
    InteractionWordKind::Single
}

const SELECTION_WORD_CONNECTORS: [char; 3] = ['_', '\'', '\u{2019}'];
const SELECTION_MANDATORY_BREAKS: [i32; 5] = [0x000A, 0x000D, 0x0085, 0x2028, 0x2029];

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
