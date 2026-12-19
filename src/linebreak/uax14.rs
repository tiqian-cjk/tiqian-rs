use alloc::vec::Vec;
use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{EastAsianWidth as Width, ExtendedPictographic, GeneralCategory as Gc, LineBreak as L},
};

use super::line_break::{BreakConstraint, BreakKind, BreakOpportunity, LineBreakAnalyzer};
use crate::core::{geometry::ScalarOffset, text::Text};

/// Unicode 18 原文断行。默认 AI 按 AL，CJ 按 NS；中文和非严格档分别改用 ID。
#[derive(Clone, Copy, Debug)]
pub struct Uax14LineBreakAnalyzer {
    pub chinese: bool,
    pub strict: bool,
}

impl Default for Uax14LineBreakAnalyzer {
    fn default() -> Self {
        Self {
            chinese: false,
            strict: true,
        }
    }
}

struct Unit {
    end: ScalarOffset,
    kind: L,
    east_asian: bool,
    initial: bool,
    final_quote: bool,
    dotted_circle: bool,
    unassigned_pictograph: bool,
    joiner: bool,
}

impl Unit {
    fn aksara(&self) -> bool {
        self.dotted_circle || matches!(self.kind, L::AK | L::AS)
    }
}

fn hard(k: L) -> bool {
    matches!(k, L::BK | L::CR | L::LF | L::NL)
}

impl LineBreakAnalyzer for Uax14LineBreakAnalyzer {
    fn analyze(&self, text: &Text) -> Vec<BreakOpportunity> {
        let len = text.scalar_len().value() as usize;
        let mut units: Vec<Unit> = Vec::with_capacity(len);
        let classes = CodePointMapData::<L>::new();
        let categories = CodePointMapData::<Gc>::new();
        let widths = CodePointMapData::<Width>::new();
        let pictographs = CodePointSetData::new::<ExtendedPictographic>();
        for (offset, ch) in text.scalar_indices() {
            let category = categories.get(ch);
            let mut kind = match classes.get(ch) {
                L::AI => {
                    if self.chinese {
                        L::ID
                    } else {
                        L::AL
                    }
                }
                L::CJ => {
                    if self.strict {
                        L::NS
                    } else {
                        L::ID
                    }
                }
                L::SA if matches!(category, Gc::NonspacingMark | Gc::SpacingMark) => L::CM,
                L::SA | L::XX | L::SG => L::AL,
                other => other,
            };
            // LB9 保留基字属性，只有末尾的 ZWJ 影响下一处断点。
            if matches!(kind, L::CM | L::ZWJ) {
                if let Some(base) = units.last_mut()
                    && !hard(base.kind)
                    && !matches!(base.kind, L::SP | L::ZW)
                {
                    base.end = offset + 1;
                    base.joiner = kind == L::ZWJ;
                    continue;
                }
                kind = L::AL;
            }
            units.push(Unit {
                end: offset + 1,
                kind,
                east_asian: matches!(
                    widths.get(ch),
                    Width::Fullwidth | Width::Wide | Width::Halfwidth
                ),
                initial: kind == L::QU && category == Gc::InitialPunctuation,
                final_quote: kind == L::QU && category == Gc::FinalPunctuation,
                dotted_circle: ch == '◌',
                unassigned_pictograph: category == Gc::Unassigned && pictographs.contains(ch),
                joiner: ch == '\u{200D}',
            });
        }

        let mut out = Vec::with_capacity(len);
        let mut non_space = None;
        let mut odd_ri = false;
        let mut numeric = false;
        let mut offset = ScalarOffset::ZERO;
        for (i, unit) in units.iter().enumerate() {
            while offset + 1 < unit.end {
                offset += 1;
                out.push(point(
                    offset,
                    BreakKind::Forbidden,
                    "LB9",
                    BreakConstraint::General,
                ));
            }
            offset = unit.end;
            let k = unit.kind;
            if k != L::SP {
                non_space = Some(i);
            }
            odd_ri = k == L::RI && !odd_ri;
            let after_numeric = numeric && matches!(k, L::CL | L::CP);
            numeric = k == L::NU || (numeric && matches!(k, L::SY | L::IS));
            out.push(boundary(
                &units,
                i,
                non_space,
                odd_ri,
                numeric,
                after_numeric,
            ));
        }
        out
    }
}

fn point(
    index: ScalarOffset,
    kind: BreakKind,
    _rule: &'static str,
    constraint: BreakConstraint,
) -> BreakOpportunity {
    BreakOpportunity {
        index,
        kind,
        constraint,
        penalty: 0,
        #[cfg(feature = "debug-info")]
        reason: _rule.into(),
    }
}

/// 按 UAX #14 的优先级判定单元末尾的断点。上下文由扫描器维护，避免反向查找长串空格或数字。
fn boundary(
    u: &[Unit],
    i: usize,
    non_space: Option<usize>,
    odd_ri: bool,
    numeric: bool,
    after_numeric: bool,
) -> BreakOpportunity {
    use BreakConstraint::*;
    use BreakKind::*;
    let left = &u[i];
    let at = left.end;
    let Some(right) = u.get(i + 1) else {
        return point(at, Required, "LB3", General);
    };
    let (a, b) = (left.kind, right.kind);
    let prior = non_space.map(|j| u[j].kind);
    let before = i.checked_sub(1).map(|j| &u[j]);
    let prev = before.map(|x| x.kind);
    let following = u.get(i + 2);
    let next = following.map(|x| x.kind);
    let letter = |k| matches!(k, L::AL | L::HL);
    let hangul = |k| matches!(k, L::JL | L::JV | L::JT | L::H2 | L::H3);
    let affix = |k| matches!(k, L::PR | L::PO);
    let ideograph = |k| matches!(k, L::ID | L::EB | L::EM);
    let quote = match (a, b) {
        (L::QU, L::QU) => BetweenQuotes,
        (L::QU, _) => AfterQuote,
        _ => BeforeQuote,
    };
    let (kind, rule, constraint) = match (a, b) {
        (L::BK, _) => (Required, "LB4", General),
        (L::CR, L::LF) => (Forbidden, "LB5", General),
        _ if hard(a) => (Required, "LB5", General),
        _ if hard(b) => (Forbidden, "LB6", BeforeMandatory),
        (_, L::SP) => (Forbidden, "LB7", BeforeSpace),
        (_, L::ZW) => (Forbidden, "LB7", General),
        _ if prior == Some(L::ZW) => (Allowed, "LB8", General),
        _ if left.joiner => (Forbidden, "LB8a", General),
        (L::WJ, _) | (_, L::WJ) => (Forbidden, "LB11", General),
        (L::GL, _) => (Forbidden, "LB12", General),
        (_, L::GL) if !matches!(a, L::SP | L::HY | L::HH) => (Forbidden, "LB12a", General),
        (_, L::CL | L::CP | L::EX) => (Forbidden, "LB13", BeforeClosing),
        (_, L::SY) => (Forbidden, "LB13", BeforePunctuation),
        _ if prior == Some(L::OP) => (Forbidden, "LB14", AfterOpening),
        _ if non_space.is_some_and(|j| {
            u[j].initial
                && (j == 0
                    || hard(u[j - 1].kind)
                    || matches!(u[j - 1].kind, L::OP | L::QU | L::GL | L::SP | L::ZW))
        }) =>
        {
            (Forbidden, "LB15a", AfterQuote)
        }
        _ if right.final_quote
            && next.is_none_or(|k| {
                hard(k)
                    || matches!(
                        k,
                        L::SP
                            | L::GL
                            | L::WJ
                            | L::CL
                            | L::QU
                            | L::CP
                            | L::EX
                            | L::IS
                            | L::SY
                            | L::ZW
                    )
            }) =>
        {
            (Forbidden, "LB15b", BeforeQuote)
        }
        (L::SP, L::IS) if next == Some(L::NU) => (Allowed, "LB15c", General),
        (_, L::IS) => (Forbidden, "LB15d", BeforeInfix),
        (_, L::NS) if matches!(prior, Some(L::CL | L::CP)) => (Forbidden, "LB16", General),
        (_, L::B2) if prior == Some(L::B2) => (Forbidden, "LB17", General),
        (L::SP, _) => (Allowed, "LB18", General),
        _ if (b == L::QU && !right.initial) || (a == L::QU && !left.final_quote) => {
            (Forbidden, "LB19", quote)
        }
        _ if (b == L::QU && (!left.east_asian || following.is_none_or(|x| !x.east_asian)))
            || (a == L::QU && (!right.east_asian || before.is_none_or(|x| !x.east_asian))) =>
        {
            (Forbidden, "LB19a", quote)
        }
        (L::CB, _) | (_, L::CB) => (Allowed, "LB20", General),
        (L::HY | L::HH, _)
            if letter(b)
                && prev.is_none_or(|k| hard(k) || matches!(k, L::SP | L::ZW | L::CB | L::GL)) =>
        {
            (Forbidden, "LB20a", General)
        }
        (L::BB, _) => (Forbidden, "LB21", General),
        (_, L::BA | L::HH | L::HY | L::NS) => (Forbidden, "LB21", BeforePunctuation),
        (L::HY | L::HH, _) if prev == Some(L::HL) && b != L::HL => (Forbidden, "LB21a", General),
        (L::SY, L::HL) => (Forbidden, "LB21b", General),
        (_, L::IN) => (Forbidden, "LB22", BeforePunctuation),
        _ if (letter(a) && b == L::NU) || (a == L::NU && letter(b)) => (Forbidden, "LB23", General),
        _ if (a == L::PR && ideograph(b)) || (ideograph(a) && b == L::PO) => {
            (Forbidden, "LB23a", General)
        }
        _ if (affix(a) && letter(b)) || (letter(a) && affix(b)) => (Forbidden, "LB24", General),
        _ if ((numeric || after_numeric) && affix(b))
            || (affix(a)
                && b == L::OP
                && (next == Some(L::NU)
                    || (next == Some(L::IS) && u.get(i + 3).is_some_and(|x| x.kind == L::NU))))
            || (b == L::NU && (affix(a) || matches!(a, L::HY | L::IS) || numeric)) =>
        {
            (Forbidden, "LB25", General)
        }
        (L::JL, L::JL | L::JV | L::H2 | L::H3)
        | (L::JV | L::H2, L::JV | L::JT)
        | (L::JT | L::H3, L::JT) => (Forbidden, "LB26", General),
        _ if (hangul(a) && b == L::PO) || (a == L::PR && hangul(b)) => (Forbidden, "LB27", General),
        _ if letter(a) && letter(b) => (Forbidden, "LB28", General),
        _ if (a == L::AP && right.aksara())
            || (left.aksara() && matches!(b, L::VF | L::VI))
            || (a == L::VI
                && (b == L::AK || right.dotted_circle)
                && before.is_some_and(Unit::aksara))
            || (left.aksara() && right.aksara() && next == Some(L::VF)) =>
        {
            (Forbidden, "LB28a", General)
        }
        (L::IS, _) if letter(b) => (Forbidden, "LB29", General),
        _ if ((letter(a) || a == L::NU) && b == L::OP && !right.east_asian)
            || (a == L::CP && !left.east_asian && (letter(b) || b == L::NU)) =>
        {
            (Forbidden, "LB30", General)
        }
        (L::RI, L::RI) if odd_ri => (Forbidden, "LB30a", General),
        (_, L::EM) if a == L::EB || left.unassigned_pictograph => (Forbidden, "LB30b", General),
        _ => (Allowed, "LB31", General),
    };
    point(at, kind, rule, constraint)
}
