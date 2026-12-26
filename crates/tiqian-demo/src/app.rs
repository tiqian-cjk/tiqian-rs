use std::sync::Arc;
use std::time::{Duration, Instant};

use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::Rect;
use tiqian::core::layout_model::LayoutResult;
use tiqian::core::layout_result_replay_index::{LayoutResultReplayIndex, to_replay_index};
use tiqian::layout::paragraph_layout_engine::ParagraphLayoutEngine;
use vello::kurbo::{Affine, Rect as KurboRect};
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{Fill, color::palette::css::WHITE};
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use vello::{AaConfig, Renderer, RendererOptions, Scene};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use crate::font_backend::DemoFontCatalog;
use crate::plain_editor_demo::PlainEditorDemo;
use crate::renderer::DemoRenderer;
use crate::rich_editor::{RichBlockLayout, RichEditor, RichEditorCommand};

const INITIAL_LOGICAL_WIDTH: f64 = 720.0;
const INITIAL_LOGICAL_HEIGHT: f64 = 480.0;
const LOGICAL_PADDING: f32 = 24.0;
const WHEEL_LINE_LOGICAL: f32 = 40.0;
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(450);
const DOUBLE_CLICK_DISTANCE: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DemoMode {
    RichDocument,
    PlainEditor,
}

pub struct DesktopParagraphDemo {
    catalog: DemoFontCatalog,
    engine: ParagraphLayoutEngine,
    context: RenderContext,
    renderers: Vec<Option<Renderer>>,
    state: RenderState,
    scene: Scene,
    mode: DemoMode,
    rich: RichEditor,
    plain: PlainEditorDemo,
    scroll_y: i32,
    plain_scroll_y: i32,
    plain_content_height: f32,
    modifiers: ModifiersState,
    cursor_position: PhysicalPosition<f64>,
    dragging: bool,
    click_count: u32,
    last_click_time: Option<Instant>,
    last_click_position: PhysicalPosition<f64>,
}

#[derive(Debug)]
enum RenderState {
    Active {
        surface: Box<RenderSurface<'static>>,
        valid_surface: bool,
        window: Arc<Window>,
    },
    Suspended(Option<Arc<Window>>),
}

struct WindowMetrics {
    padding: u32,
    content_width: f32,
    viewport_height: f32,
    scale: f32,
}

fn window_metrics(window: &Window) -> WindowMetrics {
    let scale = window.scale_factor() as f32;
    let size = window.inner_size();
    let padding = (LOGICAL_PADDING * scale).round().max(0.0) as u32;
    let content_width = size.width.saturating_sub(padding.saturating_mul(2)).max(1) as f32;
    let viewport_height = size.height.saturating_sub(padding.saturating_mul(2)) as f32;
    WindowMetrics {
        padding,
        content_width,
        viewport_height,
        scale,
    }
}

fn clamp_scroll(scroll: i32, content_height: f32, viewport_height: f32) -> i32 {
    let maximum = (content_height - viewport_height).ceil().max(0.0) as i32;
    scroll.clamp(0, maximum)
}

fn page_rect_to_window(rect: Rect, padding: i32, scroll_y: i32) -> Rect {
    Rect {
        left: rect.left + padding as f32,
        right: rect.right + padding as f32,
        top: rect.top + padding as f32 - scroll_y as f32,
        bottom: rect.bottom + padding as f32 - scroll_y as f32,
    }
}

fn paint_fill_rect(scene: &mut Scene, rect: Rect, color: AlphaColor<Srgb>) {
    let shape = KurboRect::new(
        rect.left as f64,
        rect.top as f64,
        rect.right as f64,
        rect.bottom as f64,
    );
    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &shape);
}

impl DesktopParagraphDemo {
    pub fn new(catalog: DemoFontCatalog, rich: RichEditor) -> Self {
        let engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog.clone())).build();
        Self {
            catalog,
            engine,
            context: RenderContext::new(),
            renderers: Vec::new(),
            state: RenderState::Suspended(None),
            scene: Scene::new(),
            mode: DemoMode::RichDocument,
            rich,
            plain: PlainEditorDemo::new(),
            scroll_y: 0,
            plain_scroll_y: 0,
            plain_content_height: 0.0,
            modifiers: ModifiersState::empty(),
            cursor_position: PhysicalPosition::new(0.0, 0.0),
            dragging: false,
            click_count: 0,
            last_click_time: None,
            last_click_position: PhysicalPosition::new(0.0, 0.0),
        }
    }

    fn current_scroll(&self) -> i32 {
        match self.mode {
            DemoMode::RichDocument => self.scroll_y,
            DemoMode::PlainEditor => self.plain_scroll_y,
        }
    }

    fn content_point(&self, window: &Window, position: PhysicalPosition<f64>) -> (f32, f32) {
        let metrics = window_metrics(window);
        (
            position.x as f32 - metrics.padding as f32,
            position.y as f32 - metrics.padding as f32 + self.current_scroll() as f32,
        )
    }

    fn set_window_title(&self, window: &Window) {
        let title = match self.mode {
            DemoMode::RichDocument => {
                "Tiqian paragraph demo — RichDocument（点击段落编辑，F1 切换 PlainEditor，Esc 取消焦点）"
            }
            DemoMode::PlainEditor => "Tiqian paragraph demo — PlainEditor（F1 切换 RichDocument）",
        };
        window.set_title(title);
    }

    fn toggle_mode(&mut self, window: &Window) {
        let metrics = window_metrics(window);
        match self.mode {
            DemoMode::RichDocument => {
                if self.rich.is_composing() {
                    self.rich
                        .clear_preedit(&mut self.engine, metrics.content_width, metrics.scale);
                }
                self.mode = DemoMode::PlainEditor;
            }
            DemoMode::PlainEditor => {
                if self.plain.is_composing() {
                    self.plain.clear_preedit(
                        &mut self.engine,
                        metrics.content_width,
                        metrics.scale,
                    );
                }
                self.mode = DemoMode::RichDocument;
            }
        }
        self.set_window_title(window);
        window.request_redraw();
    }

    fn dispatch_command(&mut self, window: &Window, command: RichEditorCommand) {
        let metrics = window_metrics(window);
        match self.mode {
            DemoMode::RichDocument => self.rich.apply_command(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                command,
            ),
            DemoMode::PlainEditor => self.plain.apply_command(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                command,
            ),
        }
        self.ensure_cursor_visible(window);
        window.request_redraw();
    }

    fn ensure_cursor_visible(&mut self, window: &Window) {
        let metrics = window_metrics(window);
        match self.mode {
            DemoMode::RichDocument => {
                if let Some(rect) = self.rich.active_cursor_geometry(1.0) {
                    if rect.top < self.scroll_y as f32 {
                        self.scroll_y = rect.top.floor().max(0.0) as i32;
                    } else if rect.bottom > self.scroll_y as f32 + metrics.viewport_height {
                        self.scroll_y =
                            (rect.bottom - metrics.viewport_height).ceil().max(0.0) as i32;
                    }
                    self.scroll_y = clamp_scroll(
                        self.scroll_y,
                        self.rich.page_height(),
                        metrics.viewport_height,
                    );
                }
            }
            DemoMode::PlainEditor => {
                let view =
                    self.plain
                        .layout(&mut self.engine, metrics.content_width, metrics.scale);
                let cursor = view.cursor_geometry(1.0);
                let content_height = view.result().size.height;
                self.plain_content_height = content_height;
                drop(view);
                if let Some(rect) = cursor {
                    if rect.top < self.plain_scroll_y as f32 {
                        self.plain_scroll_y = rect.top.floor().max(0.0) as i32;
                    } else if rect.bottom > self.plain_scroll_y as f32 + metrics.viewport_height {
                        self.plain_scroll_y =
                            (rect.bottom - metrics.viewport_height).ceil().max(0.0) as i32;
                    }
                    self.plain_scroll_y =
                        clamp_scroll(self.plain_scroll_y, content_height, metrics.viewport_height);
                }
            }
        }
    }

    fn handle_keyboard(&mut self, window: &Window, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        if matches!(event.logical_key, Key::Named(NamedKey::F1)) {
            self.toggle_mode(window);
            return;
        }
        let action_mod = self.modifiers.control_key() || self.modifiers.super_key();
        let shift = self.modifiers.shift_key();
        let composing = match self.mode {
            DemoMode::RichDocument => self.rich.is_composing(),
            DemoMode::PlainEditor => self.plain.is_composing(),
        };
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
            let metrics = window_metrics(window);
            match self.mode {
                DemoMode::RichDocument => {
                    if composing {
                        self.rich.clear_preedit(
                            &mut self.engine,
                            metrics.content_width,
                            metrics.scale,
                        );
                    } else {
                        self.rich.clear_focus(
                            &mut self.engine,
                            metrics.content_width,
                            metrics.scale,
                        );
                    }
                }
                DemoMode::PlainEditor => {
                    if composing {
                        self.plain.clear_preedit(
                            &mut self.engine,
                            metrics.content_width,
                            metrics.scale,
                        );
                    } else {
                        self.plain.collapse_selection();
                    }
                }
            }
            window.request_redraw();
            return;
        }
        if composing {
            return;
        }
        if action_mod {
            if let Key::Character(character) = &event.logical_key {
                match character.to_lowercase().as_str() {
                    "a" => {
                        self.dispatch_command(window, RichEditorCommand::SelectAll);
                        return;
                    }
                    "c" => {
                        let text = match self.mode {
                            DemoMode::RichDocument => self.rich.copy_selection_text(),
                            DemoMode::PlainEditor => self.plain.copy_selection_text(),
                        };
                        if let Some(text) = text
                            && let Ok(mut clipboard) = arboard::Clipboard::new()
                        {
                            let _ = clipboard.set_text(text.as_str().to_owned());
                        }
                        return;
                    }
                    "x" => {
                        let metrics = window_metrics(window);
                        let text = match self.mode {
                            DemoMode::RichDocument => self.rich.cut_selection_text(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                            ),
                            DemoMode::PlainEditor => self.plain.cut_selection_text(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                            ),
                        };
                        if let Some(text) = text {
                            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                                let _ = clipboard.set_text(text.as_str().to_owned());
                            }
                            self.ensure_cursor_visible(window);
                            window.request_redraw();
                        }
                        return;
                    }
                    "v" => {
                        let text = arboard::Clipboard::new()
                            .ok()
                            .and_then(|mut clipboard| clipboard.get_text().ok())
                            .unwrap_or_default();
                        if !text.is_empty() {
                            self.dispatch_command(window, RichEditorCommand::InsertText(text));
                        }
                        return;
                    }
                    _ => {}
                }
            }
            if matches!(event.logical_key, Key::Named(NamedKey::ArrowLeft)) {
                self.dispatch_command(
                    window,
                    if shift {
                        RichEditorCommand::SelectWordLeft
                    } else {
                        RichEditorCommand::MoveWordLeft
                    },
                );
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::ArrowRight)) {
                self.dispatch_command(
                    window,
                    if shift {
                        RichEditorCommand::SelectWordRight
                    } else {
                        RichEditorCommand::MoveWordRight
                    },
                );
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::Backspace)) {
                self.dispatch_command(window, RichEditorCommand::DeleteWordBackward);
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::Delete)) {
                self.dispatch_command(window, RichEditorCommand::DeleteWordForward);
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::Home)) {
                self.dispatch_command(
                    window,
                    if shift {
                        RichEditorCommand::SelectBlockStart
                    } else {
                        RichEditorCommand::MoveBlockStart
                    },
                );
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::End)) {
                self.dispatch_command(
                    window,
                    if shift {
                        RichEditorCommand::SelectBlockEnd
                    } else {
                        RichEditorCommand::MoveBlockEnd
                    },
                );
            }
        } else {
            match event.logical_key {
                Key::Named(NamedKey::ArrowLeft) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectLeft
                        } else {
                            RichEditorCommand::MoveLeft
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::ArrowRight) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectRight
                        } else {
                            RichEditorCommand::MoveRight
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectUp
                        } else {
                            RichEditorCommand::MoveUp
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectDown
                        } else {
                            RichEditorCommand::MoveDown
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::Home) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectLineStart
                        } else {
                            RichEditorCommand::MoveLineStart
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::End) => {
                    self.dispatch_command(
                        window,
                        if shift {
                            RichEditorCommand::SelectLineEnd
                        } else {
                            RichEditorCommand::MoveLineEnd
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::Backspace) => {
                    self.dispatch_command(
                        window,
                        if action_mod {
                            RichEditorCommand::DeleteWordBackward
                        } else {
                            RichEditorCommand::DeleteBackward
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::Delete) => {
                    self.dispatch_command(
                        window,
                        if action_mod {
                            RichEditorCommand::DeleteWordForward
                        } else {
                            RichEditorCommand::DeleteForward
                        },
                    );
                    return;
                }
                Key::Named(NamedKey::Enter) => {
                    self.dispatch_command(window, RichEditorCommand::InsertNewline);
                    return;
                }
                _ => {}
            }
            if let Some(text) = event.text
                && !text.is_empty()
            {
                self.dispatch_command(window, RichEditorCommand::InsertText(text.to_string()));
            }
        }
    }

    fn handle_pointer_down(&mut self, window: &Window, position: PhysicalPosition<f64>) {
        let now = Instant::now();
        let close_in_time = self
            .last_click_time
            .is_some_and(|last| now.duration_since(last) <= DOUBLE_CLICK_INTERVAL);
        let close_in_space = (position.x - self.last_click_position.x).abs()
            <= DOUBLE_CLICK_DISTANCE
            && (position.y - self.last_click_position.y).abs() <= DOUBLE_CLICK_DISTANCE;
        self.click_count = if close_in_time && close_in_space {
            self.click_count.saturating_add(1).min(3)
        } else {
            1
        };
        self.last_click_time = Some(now);
        self.last_click_position = position;
        let metrics = window_metrics(window);
        let (x, y) = self.content_point(window, position);
        match self.mode {
            DemoMode::RichDocument => self.rich.pointer_down(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                x,
                y,
                self.click_count,
                self.modifiers.shift_key(),
            ),
            DemoMode::PlainEditor => self.plain.pointer_down(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                x,
                y,
                self.click_count,
                self.modifiers.shift_key(),
            ),
        }
        self.ensure_cursor_visible(window);
        window.request_redraw();
    }

    fn handle_pointer_drag(&mut self, window: &Window, position: PhysicalPosition<f64>) {
        let metrics = window_metrics(window);
        let (x, y) = self.content_point(window, position);
        match self.mode {
            DemoMode::RichDocument => self.rich.pointer_drag_extend(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                x,
                y,
            ),
            DemoMode::PlainEditor => self.plain.pointer_drag_extend(
                &mut self.engine,
                metrics.content_width,
                metrics.scale,
                x,
                y,
            ),
        }
        self.ensure_cursor_visible(window);
        window.request_redraw();
    }

    fn handle_ime(&mut self, window: &Window, event: Ime) {
        let metrics = window_metrics(window);
        match event {
            Ime::Enabled => {}
            Ime::Preedit(text, cursor) => {
                match self.mode {
                    DemoMode::RichDocument => {
                        if text.is_empty() {
                            self.rich.clear_preedit(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                            );
                        } else {
                            self.rich.set_preedit(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                                &text,
                                cursor,
                            );
                        }
                    }
                    DemoMode::PlainEditor => {
                        if text.is_empty() {
                            self.plain.clear_preedit(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                            );
                        } else {
                            self.plain.set_preedit(
                                metrics.content_width,
                                metrics.scale,
                                &text,
                                cursor,
                            );
                        }
                    }
                }
                self.ensure_cursor_visible(window);
                window.request_redraw();
            }
            Ime::Commit(text) => {
                match self.mode {
                    DemoMode::RichDocument => {
                        if self.rich.is_composing() {
                            self.rich.commit_preedit(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                                &text,
                            );
                        } else {
                            self.rich.apply_command(
                                &mut self.engine,
                                metrics.content_width,
                                metrics.scale,
                                RichEditorCommand::InsertText(text),
                            );
                        }
                    }
                    DemoMode::PlainEditor => {
                        self.plain.commit_preedit(
                            &mut self.engine,
                            metrics.content_width,
                            metrics.scale,
                            &text,
                        );
                    }
                }
                self.ensure_cursor_visible(window);
                window.request_redraw();
            }
            Ime::Disabled => {
                match self.mode {
                    DemoMode::RichDocument => self.rich.clear_preedit(
                        &mut self.engine,
                        metrics.content_width,
                        metrics.scale,
                    ),
                    DemoMode::PlainEditor => self.plain.clear_preedit(
                        &mut self.engine,
                        metrics.content_width,
                        metrics.scale,
                    ),
                }
                window.request_redraw();
            }
        }
    }

    fn scroll_current(&mut self, window: &Window, delta: f32) {
        let metrics = window_metrics(window);
        match self.mode {
            DemoMode::RichDocument => {
                self.scroll_y = clamp_scroll(
                    (self.scroll_y as f32 + delta).round() as i32,
                    self.rich.page_height(),
                    metrics.viewport_height,
                );
            }
            DemoMode::PlainEditor => {
                let view =
                    self.plain
                        .layout(&mut self.engine, metrics.content_width, metrics.scale);
                self.plain_content_height = view.result().size.height;
                drop(view);
                self.plain_scroll_y = clamp_scroll(
                    (self.plain_scroll_y as f32 + delta).round() as i32,
                    self.plain_content_height,
                    metrics.viewport_height,
                );
            }
        }
        window.request_redraw();
    }

    fn paint_document(
        scene: &mut Scene,
        layout: &LayoutResult,
        replay_index: &LayoutResultReplayIndex,
        x: i32,
        y: i32,
        renderer: &DemoRenderer<'_>,
        selection_rects: &[Rect],
    ) -> Result<(), String> {
        let renderer = renderer.translated(x as f32, y as f32);
        // 版心参考线与预留区只用于观察截断，不加入正文或选区。
        if layout.input.paragraph_style.inline_ellipsis.is_some()
            || layout.input.paragraph_style.block_ellipsis.is_some()
        {
            let right = x as f32 + layout.input.constraints.max_width();
            for line in &layout.lines {
                let Some(ellipsis) = &line.ellipsis else {
                    continue;
                };
                let edge = Rect {
                    left: right - 1.0,
                    right,
                    top: y as f32 + line.top,
                    bottom: y as f32 + line.bottom,
                };
                if ellipsis.offset > 0.0 {
                    paint_fill_rect(
                        scene,
                        Rect {
                            left: right - ellipsis.offset,
                            ..edge
                        },
                        AlphaColor::<Srgb>::from_rgba8(224, 242, 234, 255),
                    );
                }
                paint_fill_rect(
                    scene,
                    edge,
                    AlphaColor::<Srgb>::from_rgba8(191, 94, 68, 255),
                );
            }
        }
        renderer.paint_rich_text_backgrounds(scene, layout, replay_index)?;
        for rect in selection_rects {
            paint_fill_rect(
                scene,
                *rect,
                AlphaColor::<Srgb>::from_rgba8(59, 130, 246, 80),
            );
        }
        renderer.paint_body(scene, layout, replay_index)?;
        renderer.paint_rich_text_lines(scene, layout, replay_index)?;
        renderer.paint_decorations(scene, layout, replay_index)?;
        renderer.paint_annotations(scene, layout)?;
        Ok(())
    }

    fn render(&mut self, physical_size: PhysicalSize<u32>) -> Result<(), String> {
        if physical_size.width == 0 || physical_size.height == 0 {
            return Ok(());
        }
        let window = match &self.state {
            RenderState::Active {
                valid_surface: true,
                window,
                ..
            } => window.clone(),
            RenderState::Active { .. } => return Ok(()),
            RenderState::Suspended(_) => {
                return Err("redraw requested before the demo window was created".to_owned());
            }
        };
        let metrics = window_metrics(&window);
        let scale = metrics.scale;
        let padding_i = metrics.padding as i32;
        let renderer = DemoRenderer::new(&self.catalog, scale);
        self.scene.reset();

        let ime_area: Option<Rect> = match self.mode {
            DemoMode::RichDocument => {
                self.rich
                    .sync_layout(&mut self.engine, metrics.content_width, scale);
                self.scroll_y = clamp_scroll(
                    self.scroll_y,
                    self.rich.page_height(),
                    metrics.viewport_height,
                );
                let viewport_top = self.scroll_y as f32;
                let viewport_bottom = viewport_top + metrics.viewport_height;
                let active_index = self.rich.active_block();
                let selection_rects: Vec<Rect> = self
                    .rich
                    .active_selection_geometry()
                    .into_iter()
                    .map(|rect| page_rect_to_window(rect, padding_i, self.scroll_y))
                    .collect();
                for (index, block) in self.rich.page_blocks().iter().enumerate() {
                    if block.paint_bottom <= viewport_top || block.paint_top >= viewport_bottom {
                        continue;
                    }
                    let block_y = padding_i - self.scroll_y + block.y.round() as i32;
                    match &block.layout {
                        RichBlockLayout::Paragraph { layout, replay }
                        | RichBlockLayout::NarrowParagraph { layout, replay, .. } => {
                            let selection = if active_index == Some(index) {
                                selection_rects.as_slice()
                            } else {
                                &[]
                            };
                            Self::paint_document(
                                &mut self.scene,
                                layout,
                                replay,
                                padding_i,
                                block_y,
                                &renderer,
                                selection,
                            )?;
                        }
                        RichBlockLayout::ListItem {
                            marker_layout,
                            marker_replay,
                            body_layout,
                            body_replay,
                            marker_y,
                            gutter,
                        } => {
                            let marker_y =
                                padding_i - self.scroll_y + (block.y + *marker_y).round() as i32;
                            Self::paint_document(
                                &mut self.scene,
                                marker_layout,
                                marker_replay,
                                padding_i,
                                marker_y,
                                &renderer,
                                &[],
                            )?;
                            let body_x = padding_i + gutter.round() as i32;
                            let selection = if active_index == Some(index) {
                                selection_rects.as_slice()
                            } else {
                                &[]
                            };
                            Self::paint_document(
                                &mut self.scene,
                                body_layout,
                                body_replay,
                                body_x,
                                block_y,
                                &renderer,
                                selection,
                            )?;
                        }
                        RichBlockLayout::Section => {}
                    }
                }
                if let Some(cursor) = self.rich.active_cursor_geometry((1.5 * scale).max(1.0)) {
                    paint_fill_rect(
                        &mut self.scene,
                        page_rect_to_window(cursor, padding_i, self.scroll_y),
                        AlphaColor::<Srgb>::from_rgba8(17, 24, 39, 255),
                    );
                }
                self.rich
                    .active_ime_cursor_area()
                    .map(|rect| page_rect_to_window(rect, padding_i, self.scroll_y))
            }
            DemoMode::PlainEditor => {
                let view = self
                    .plain
                    .layout(&mut self.engine, metrics.content_width, scale);
                let result = view.result();
                let replay = to_replay_index(result);
                self.plain_content_height = result.size.height;
                self.plain_scroll_y = clamp_scroll(
                    self.plain_scroll_y,
                    self.plain_content_height,
                    metrics.viewport_height,
                );
                let origin_x = padding_i;
                let origin_y = padding_i - self.plain_scroll_y;
                let selection_rects: Vec<Rect> = view
                    .selection_geometry()
                    .into_iter()
                    .map(|rect| page_rect_to_window(rect, padding_i, self.plain_scroll_y))
                    .collect();
                Self::paint_document(
                    &mut self.scene,
                    result,
                    &replay,
                    origin_x,
                    origin_y,
                    &renderer,
                    &selection_rects,
                )?;
                if let Some(cursor) = view.cursor_geometry((1.5 * scale).max(1.0)) {
                    paint_fill_rect(
                        &mut self.scene,
                        page_rect_to_window(cursor, padding_i, self.plain_scroll_y),
                        AlphaColor::<Srgb>::from_rgba8(17, 24, 39, 255),
                    );
                }
                Some(page_rect_to_window(
                    view.ime_cursor_area(),
                    padding_i,
                    self.plain_scroll_y,
                ))
            }
        };
        if let Some(area) = ime_area {
            window.set_ime_cursor_area(
                PhysicalPosition::new(area.left.round() as i32, area.top.round() as i32),
                PhysicalSize::new(
                    (area.right - area.left).max(1.0).round() as u32,
                    (area.bottom - area.top).max(1.0).round() as u32,
                ),
            );
        }

        window.pre_present_notify();
        let RenderState::Active { surface, .. } = &mut self.state else {
            return Err("redraw requested before the demo surface was created".to_owned());
        };
        let device_handle = &self.context.devices[surface.dev_id];
        self.renderers[surface.dev_id]
            .as_mut()
            .ok_or_else(|| "demo renderer was not created for the active GPU device".to_owned())?
            .render_to_texture(
                &device_handle.device,
                &device_handle.queue,
                &self.scene,
                &surface.target_view,
                &vello::RenderParams {
                    base_color: WHITE,
                    width: surface.config.width,
                    height: surface.config.height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|error| format!("Vello scene render failed: {error}"))?;
        let surface_texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                return Err("GPU surface configuration became outdated".to_owned());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err("GPU surface was lost".to_owned());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("GPU surface acquisition failed validation".to_owned());
            }
        };
        let mut encoder =
            device_handle
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Tiqian paragraph demo surface blit"),
                });
        surface.blitter.copy(
            &device_handle.device,
            &mut encoder,
            &surface.target_view,
            &surface_texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        device_handle.queue.submit([encoder.finish()]);
        device_handle.queue.present(surface_texture);
        device_handle
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|error| {
                format!("GPU device poll failed after presenting paragraph demo: {error}")
            })?;
        Ok(())
    }

    fn request_layout_and_redraw(&self) {
        let RenderState::Active { window, .. } = &self.state else {
            return;
        };
        window.request_redraw();
    }
}

impl ApplicationHandler for DesktopParagraphDemo {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let RenderState::Suspended(cached_window) = &mut self.state else {
            return;
        };
        let window = cached_window.take().unwrap_or_else(|| {
            Arc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_title("Tiqian paragraph demo")
                            .with_inner_size(LogicalSize::new(
                                INITIAL_LOGICAL_WIDTH,
                                INITIAL_LOGICAL_HEIGHT,
                            )),
                    )
                    .expect("paragraph-demo window creation failed"),
            )
        });
        let size = window.inner_size();
        let surface = pollster::block_on(self.context.create_surface(
            window.clone(),
            size.width,
            size.height,
            wgpu::PresentMode::AutoVsync,
        ))
        .expect("paragraph-demo GPU surface creation failed");
        self.renderers
            .resize_with(self.context.devices.len(), || None);
        self.renderers[surface.dev_id].get_or_insert_with(|| {
            Renderer::new(
                &self.context.devices[surface.dev_id].device,
                RendererOptions {
                    use_cpu: false,
                    ..Default::default()
                },
            )
            .expect("paragraph-demo GPU renderer creation failed")
        });
        window.set_ime_allowed(true);
        self.set_window_title(&window);
        self.state = RenderState::Active {
            surface: Box::new(surface),
            valid_surface: size.width != 0 && size.height != 0,
            window,
        };
        self.request_layout_and_redraw();
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let RenderState::Active { window, .. } = &self.state {
            self.state = RenderState::Suspended(Some(window.clone()));
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let window = match &self.state {
            RenderState::Active { window, .. } if window.id() == window_id => window.clone(),
            _ => return,
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                let RenderState::Active {
                    surface,
                    valid_surface,
                    ..
                } = &mut self.state
                else {
                    return;
                };
                if size.width != 0 && size.height != 0 {
                    self.context
                        .resize_surface(surface, size.width, size.height);
                    *valid_surface = true;
                    self.request_layout_and_redraw();
                } else {
                    *valid_surface = false;
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.request_layout_and_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_position = position;
                if self.dragging {
                    self.handle_pointer_drag(&window, position);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    self.dragging = true;
                    self.handle_pointer_down(&window, self.cursor_position);
                }
                ElementState::Released => {
                    self.dragging = false;
                }
            },
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_keyboard(&window, event);
            }
            WindowEvent::Ime(event) => {
                self.handle_ime(&window, event);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = window.scale_factor() as f32;
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * WHEEL_LINE_LOGICAL * scale,
                    MouseScrollDelta::PixelDelta(position) => -position.y as f32,
                };
                self.scroll_current(&window, delta);
            }
            WindowEvent::RedrawRequested => {
                let size = window.inner_size();
                if let Err(error) = self.render(size) {
                    eprintln!("paragraph-demo render failed: {error}");
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{DemoDocumentDemoBlock, build_document, build_document_demo};
    use tiqian::core::geometry::LayoutConstraints;
    use tiqian::core::geometry::ScalarOffset;

    fn layout_signature(result: &LayoutResult) -> Vec<(ScalarOffset, ScalarOffset, String)> {
        result
            .lines
            .iter()
            .map(|line| {
                (
                    line.range.start(),
                    line.range.end(),
                    format!("{:?}", line.end_reason),
                )
            })
            .collect()
    }

    fn assert_replayable(catalog: &DemoFontCatalog, result: &LayoutResult) {
        assert!(
            result
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .chain(result.lines.iter().flat_map(|line| &line.hyphen_glyphs))
                .all(|glyph| glyph.render_font_face.is_some())
        );
        let mut scene = Scene::new();
        let renderer = DemoRenderer::new(catalog, 1.0);
        let replay_index = to_replay_index(result);
        renderer
            .paint_rich_text_backgrounds(&mut scene, result, &replay_index)
            .unwrap();
        renderer
            .paint_body(&mut scene, result, &replay_index)
            .unwrap();
        renderer
            .paint_rich_text_lines(&mut scene, result, &replay_index)
            .unwrap();
        renderer
            .paint_decorations(&mut scene, result, &replay_index)
            .unwrap();
        renderer.paint_annotations(&mut scene, result).unwrap();
        assert!(!scene.encoding().draw_tags.is_empty());
    }

    #[test]
    fn width_round_trip_restores_the_same_layout() {
        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog.clone())).build();
        let wide_document = build_document(640.0, 1.0);
        let narrow_document = build_document(240.0, 1.0);
        let restored_document = build_document(640.0, 1.0);
        let wide = engine.layout(wide_document.input.clone());
        let narrow = engine.layout(narrow_document.input.clone());
        let restored = engine.layout(restored_document.input.clone());
        assert!(
            wide.lines.len() != narrow.lines.len()
                || layout_signature(&wide) != layout_signature(&narrow)
        );
        assert_eq!(layout_signature(&wide), layout_signature(&restored));
        assert_eq!(wide.input.content.text, narrow.input.content.text);
        assert_eq!(wide.input.content.text, restored.input.content.text);
        assert_eq!(
            wide.input.content.source_boundaries,
            narrow.input.content.source_boundaries
        );
        assert_eq!(
            wide.input.content.source_boundaries,
            restored.input.content.source_boundaries
        );
        assert_replayable(&catalog, &wide);
        assert_replayable(&catalog, &narrow);
        assert_replayable(&catalog, &restored);
    }

    #[test]
    fn demo_blocks_are_all_layout_and_replayable() {
        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog.clone())).build();
        let document = build_document_demo(640.0, 1.0);
        for block in document.blocks {
            match block {
                DemoDocumentDemoBlock::Paragraph(document) => {
                    let result = engine.layout(document.input.clone());
                    assert_replayable(&catalog, &result);
                }
                DemoDocumentDemoBlock::NarrowParagraph {
                    document,
                    max_width,
                } => {
                    let mut input = document.input.clone();
                    input.constraints = LayoutConstraints::with_defaults(max_width);
                    let result = engine.layout(input);
                    assert_replayable(&catalog, &result);
                }
                DemoDocumentDemoBlock::ListItem { marker, body } => {
                    let marker_result = engine.layout(marker.input.clone());
                    let body_result = engine.layout(body.input.clone());
                    assert_replayable(&catalog, &marker_result);
                    assert_replayable(&catalog, &body_result);
                }
                DemoDocumentDemoBlock::Section { .. } => {}
            }
        }
    }

    #[test]
    fn formal_sample_uses_span_selected_font_faces() {
        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
        let document = build_document_demo(640.0, 1.0);
        let mut expected_faces = vec![
            ("黑体", 0, "demo-cjk"),
            ("宋体", 0, "demo-serif"),
            ("sans-serif", 0, "demo-latin"),
            ("serif", 1, "demo-serif"),
            ("monospace", 0, "demo-monospace"),
            ("editorial-notes.md", 0, "demo-monospace"),
            ("👩🏽‍💻", 0, "demo-emoji"),
            ("👨‍👩‍👧‍👦", 0, "demo-emoji"),
            ("🇨🇳", 0, "demo-emoji"),
            ("1️⃣", 0, "demo-emoji"),
            ("✈️", 0, "demo-emoji"),
            ("office affinity waffle", 0, "demo-garamond"),
            ("-> <= := != === //", 0, "demo-monospace"),
        ];

        for block in document.blocks {
            let documents = match block {
                DemoDocumentDemoBlock::Paragraph(document) => vec![document],
                DemoDocumentDemoBlock::NarrowParagraph { document, .. } => vec![document],
                DemoDocumentDemoBlock::ListItem { marker, body } => vec![*marker, *body],
                DemoDocumentDemoBlock::Section { .. } => Vec::new(),
            };
            for document in documents {
                let layout = engine.layout(document.input);
                expected_faces.retain(|(text, occurrence, expected_face)| {
                    let Some((byte_start, _)) = layout
                        .input
                        .content
                        .text
                        .as_str()
                        .match_indices(text)
                        .nth(*occurrence)
                    else {
                        return true;
                    };
                    let range_start = layout
                        .input
                        .content
                        .text
                        .scalar_offset_at(byte_start)
                        .expect("match start must be a Unicode scalar boundary");
                    let range_end = range_start + text.chars().count() as i32;
                    // cluster 的字体面就是绘制时实际使用的面，与 shaping 决策同源。
                    let clusters: Vec<_> = layout
                        .clusters
                        .iter()
                        .filter(|cluster| {
                            cluster.range.start() >= range_start && cluster.range.end() <= range_end
                        })
                        .collect();
                    let matches_expected_face = !clusters.is_empty()
                        && clusters.iter().all(|cluster| {
                            cluster
                                .font_face
                                .as_ref()
                                .is_some_and(|face| face.resource_id() == *expected_face)
                        });
                    !matches_expected_face
                });
            }
        }

        assert!(
            expected_faces.is_empty(),
            "missing span-selected faces: {expected_faces:?}"
        );
    }

    #[test]
    fn closing_paragraph_combines_italic_bold_and_larger_text_style() {
        let document = build_document_demo(640.0, 1.0)
            .blocks
            .into_iter()
            .find_map(|block| match block {
                DemoDocumentDemoBlock::Paragraph(document)
                    if document
                        .input
                        .content
                        .text
                        .as_str()
                        .starts_with("好的中文排版不会抢在文字之前") =>
                {
                    Some(document)
                }
                _ => None,
            })
            .expect("demo must contain the closing paragraph");
        let text = document.input.content.text.as_str();
        let (byte_start, _) = text
            .match_indices("连贯、安静而从容")
            .next()
            .expect("closing paragraph must contain its highlighted text");
        let start = document
            .input
            .content
            .text
            .scalar_offset_at(byte_start)
            .expect("match start must be a Unicode scalar boundary");
        let style = document
            .input
            .content
            .spans
            .iter()
            .find(|span| start >= span.range.start() && start < span.range.end())
            .expect("closing highlight must have a generated text style");

        assert_eq!(
            "好的中文排版不会抢在文字之前引人注意，却能让阅读更加连贯、安静而从容。字形、标点、注文和段落彼此协调，长篇正文才能在不同版面中保持稳定的节奏。",
            text
        );
        assert!(style.style.italic);
        assert_eq!(700, style.style.font_weight);
        assert_eq!(19.5, style.style.font_size);
    }

    #[test]
    fn default_window_sample_exhibits_hanging_punctuation_and_hyphenation() {
        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
        let document = build_document_demo(672.0, 1.0);
        let mut hanging_was_seen = false;
        let mut hyphenation_was_seen = false;

        for block in document.blocks {
            match block {
                DemoDocumentDemoBlock::Paragraph(document) => {
                    let is_mixed_sample = document
                        .input
                        .content
                        .text
                        .as_str()
                        .starts_with("中文书刊经常夹用");
                    let layout = engine.layout(document.input);
                    if is_mixed_sample {
                        hyphenation_was_seen = layout
                            .lines
                            .iter()
                            .any(|line| !line.hyphen_glyphs.is_empty());
                    }
                }
                DemoDocumentDemoBlock::NarrowParagraph {
                    document,
                    max_width,
                } => {
                    let is_hanging_sample =
                        document.input.content.text.as_str() == "校样排印，宜留呼吸。";
                    let is_hyphenation_sample = document
                        .input
                        .content
                        .text
                        .as_str()
                        .starts_with("术语 internationalization");
                    let mut input = document.input;
                    input.constraints = LayoutConstraints::with_defaults(max_width);
                    let layout = engine.layout(input);
                    if is_hanging_sample {
                        hanging_was_seen = layout
                            .lines
                            .iter()
                            .any(|line| line.hanging_punctuation_advance > 0.0);
                    }
                    if is_hyphenation_sample {
                        hyphenation_was_seen = layout
                            .lines
                            .iter()
                            .any(|line| !line.hyphen_glyphs.is_empty());
                    }
                }
                DemoDocumentDemoBlock::ListItem { .. } | DemoDocumentDemoBlock::Section { .. } => {}
            }
        }

        assert!(
            hanging_was_seen,
            "default-width punctuation sample must exhibit hanging punctuation"
        );
        assert!(
            hyphenation_was_seen,
            "default-width mixed sample must exhibit English hyphenation"
        );
    }

    #[test]
    fn narrow_demo_word_uses_hyphens_at_multiple_line_ends() {
        let catalog = DemoFontCatalog::load().unwrap();
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build();
        let document = build_document_demo(672.0, 1.0);
        let mut input = document
            .blocks
            .into_iter()
            .find_map(|block| match block {
                DemoDocumentDemoBlock::NarrowParagraph { document, .. }
                    if document
                        .input
                        .content
                        .text
                        .as_str()
                        .starts_with("术语 internationalization") =>
                {
                    Some(document.input)
                }
                _ => None,
            })
            .expect("demo must contain the narrow hyphenation sample");
        input.constraints = LayoutConstraints::with_defaults(4.0 * input.text_style.font_size);
        let result = engine.layout(input);
        let hyphenated_lines = result
            .lines
            .iter()
            .filter(|line| !line.hyphen_glyphs.is_empty())
            .count();

        assert!(
            hyphenated_lines >= 2,
            "expected multiple hyphenated line ends: {:?}",
            result
                .lines
                .iter()
                .map(|line| (line.range, line.hyphen_advance))
                .collect::<Vec<_>>()
        );
    }
}
