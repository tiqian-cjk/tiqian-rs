use tiqian::api::{ParagraphBuilder, RubyAnnotation, TextStyleOverride};
use tiqian::core::geometry::LayoutConstraints;
use tiqian::core::text_model::{
    ParagraphStyle, RichTextBackgroundPaint, RichTextLinePaint, RichTextLinePattern, RichTextPaint,
    TextStyle,
};

#[derive(Clone)]
pub struct DemoDocument {
    pub input: tiqian::core::text_model::LayoutInput,
}

/// Private block model for the desktop demo sample.
pub struct DemoDocumentDemo {
    pub blocks: Vec<DemoDocumentDemoBlock>,
}

#[allow(dead_code)]
pub enum DemoDocumentDemoBlock {
    Paragraph(DemoDocument),
    NarrowParagraph {
        document: DemoDocument,
        max_width: f32,
    },
    ListItem {
        marker: Box<DemoDocument>,
        body: Box<DemoDocument>,
    },
    Section {
        height: f32,
    },
}

#[allow(dead_code)]
pub fn build_document(physical_content_width: f32, physical_scale: f32) -> DemoDocument {
    let body = TextStyle::builder()
        .font_families(vec!["Source Han Sans SC".to_owned()])
        .font_size(16.0 * physical_scale)
        .build();
    paragraph(
        physical_content_width,
        body,
        ParagraphStyle::default(),
        |builder| {
            builder.with_background(
                background_paint(physical_scale),
                &[RichTextPaint::Fill {
                    argb: 0xFFFDE68A_u32 as i32,
                }],
                |builder| builder.push("中文"),
            );
            builder.push("，。……——");
            builder.with_text_style(inter_style(16.0 * physical_scale), |builder| {
                builder.with_color(0xFF2563EB_u32 as i32, |builder| {
                    builder.with_underline(dashed_paint(physical_scale), |builder| {
                        builder.push("English")
                    });
                });
            });
            builder.push("\n");
            builder.with_ruby(RubyAnnotation::pinyin("zhōng wén"), |builder| {
                builder.push("中文");
            });
            builder.push("「");
            builder.emphasis("括号");
            builder.push("」，");
            builder.mourning("句号");
            builder.push("。");
            builder.with_ruby(RubyAnnotation::bopomofo("ㄓㄨˋ ㄧㄣ"), |builder| {
                builder.push("中文");
            });
            builder.push("；中文, ");
            builder.proper_noun("punctuation");
            builder.push(". English；中文—…“");
            builder.book_title("text");
            builder.push("”中文");
        },
    )
}

/// Builds the formal feature-inspection sample displayed by the desktop demo.
///
/// 兼容 bench 与既有测试的投影封装；持久文档模型在 `rich_document`。
pub fn build_document_demo(physical_content_width: f32, physical_scale: f32) -> DemoDocumentDemo {
    let document = crate::rich_document::build_sample_document();
    let blocks = document
        .blocks
        .iter()
        .map(|block| {
            match crate::rich_document::project_block(block, physical_content_width, physical_scale)
            {
                crate::rich_document::DemoBlockInput::Paragraph(input) => {
                    DemoDocumentDemoBlock::Paragraph(DemoDocument { input })
                }
                crate::rich_document::DemoBlockInput::NarrowParagraph { input, max_width } => {
                    DemoDocumentDemoBlock::NarrowParagraph {
                        document: DemoDocument { input },
                        max_width,
                    }
                }
                crate::rich_document::DemoBlockInput::ListItem { marker, body } => {
                    DemoDocumentDemoBlock::ListItem {
                        marker: Box::new(DemoDocument { input: marker }),
                        body: Box::new(DemoDocument { input: body }),
                    }
                }
                crate::rich_document::DemoBlockInput::Section { height } => {
                    DemoDocumentDemoBlock::Section { height }
                }
            }
        })
        .collect();
    DemoDocumentDemo { blocks }
}

fn paragraph(
    physical_content_width: f32,
    text_style: TextStyle,
    paragraph_style: ParagraphStyle,
    content: impl FnOnce(&mut ParagraphBuilder),
) -> DemoDocument {
    let mut builder = ParagraphBuilder::new(LayoutConstraints::with_defaults(
        physical_content_width.max(1.0),
    ));
    builder
        .text_style(text_style)
        .paragraph_style(paragraph_style);
    content(&mut builder);
    let input = builder
        .build()
        .expect("paragraph demo builder input must be valid");
    DemoDocument { input }
}

fn inter_style(font_size: f32) -> TextStyleOverride {
    TextStyleOverride::builder()
        .font_families(vec!["Inter".to_owned()])
        .font_size(font_size)
        .build()
}

/// 构造普通文本背景的几何参数；数值按 demo 的物理缩放统一换算。
fn background_paint(physical_scale: f32) -> RichTextBackgroundPaint {
    RichTextBackgroundPaint::builder()
        .horizontal_padding(2.0 * physical_scale)
        .vertical_padding(physical_scale)
        .corner_radius(3.0 * physical_scale)
        .build()
}

/// 构造 demo 使用的虚线参数。
fn dashed_paint(physical_scale: f32) -> RichTextLinePaint {
    RichTextLinePaint {
        thickness: physical_scale,
        pattern: RichTextLinePattern::Dashed {
            dash_length: 3.0 * physical_scale,
            gap_length: 2.0 * physical_scale,
        },
        adjacent_same_style_clearance: 0.0,
    }
}
