use tiqian::core::{geometry::scalar_offset, text::Text};
use tiqian::linebreak::{
    line_break::{BreakConstraint, BreakKind, LineBreakAnalyzer},
    uax14::Uax14LineBreakAnalyzer,
};

#[test]
fn unicode_18_line_break_conformance() {
    let analyzer = Uax14LineBreakAnalyzer::default();
    let mut cases = 0;
    for line in include_str!("line-break-test.txt").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let mut tokens = line.split_whitespace();
        assert_eq!(tokens.next(), Some("×"));
        let mut text = String::new();
        let mut expected = Vec::new();
        while let Some(hex) = tokens.next() {
            text.push(char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap());
            expected.push(match tokens.next().unwrap() {
                "÷" => true,
                "×" => false,
                _ => panic!("{line}"),
            });
        }
        let points = analyzer.analyze(&Text::from(text.as_str()));
        assert_eq!(expected.len(), points.len(), "{line}");
        for (i, point) in points.iter().enumerate() {
            assert_eq!(point.index, scalar_offset(i as i32 + 1), "{line}");
            assert_eq!(
                point.kind != BreakKind::Forbidden,
                expected[i],
                "{line}: {point:?}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 19346);
}

#[test]
fn language_and_strictness_resolve_ai_and_cj_independently() {
    for chinese in [false, true] {
        for strict in [false, true] {
            let analyzer = Uax14LineBreakAnalyzer { chinese, strict };
            let points = analyzer.analyze(&Text::from("A§中ぁ"));
            assert_eq!(points[0].kind == BreakKind::Allowed, chinese);
            assert_eq!(points[2].kind == BreakKind::Forbidden, strict);
        }
    }
}

#[test]
fn constraints_distinguish_decimal_breaks_and_authored_newlines() {
    use BreakConstraint::*;
    use BreakKind::*;
    let analyzer = Uax14LineBreakAnalyzer::default();
    assert!(analyzer.analyze(&Text::from("")).is_empty());
    let points = analyzer.analyze(&Text::from("a .5,\r\nb"));
    let expected = [
        (Forbidden, BeforeSpace, "LB7"),
        (Allowed, General, "LB15c"),
        (Forbidden, General, "LB25"),
        (Forbidden, BeforeInfix, "LB15d"),
        (Forbidden, BeforeMandatory, "LB6"),
        (Forbidden, General, "LB5"),
        (Required, General, "LB5"),
        (Required, General, "LB3"),
    ];
    assert_eq!(points.len(), expected.len());
    for (point, expected) in points.iter().zip(expected) {
        assert_eq!(
            (point.kind, point.constraint, point.reason.as_str()),
            expected
        );
    }
}
