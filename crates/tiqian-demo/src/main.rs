use mimalloc::MiMalloc;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

mod app;
mod font_backend;
#[cfg(feature = "editing")]
mod plain_editor_demo;
mod renderer;
mod rich_document;
#[cfg(feature = "editing")]
mod rich_editor;
#[cfg(test)]
mod sample;

fn main() -> Result<(), String> {
    let catalog = font_backend::DemoFontCatalog::load()?;
    catalog.validate_demo_faces()?;
    let event_loop = winit::event_loop::EventLoop::new()
        .map_err(|error| format!("paragraph-demo event loop creation failed: {error}"))?;
    let rich = if std::env::args_os().skip(1).any(|arg| arg == "--ellipsis") {
        rich_editor::RichEditor::with_document(rich_document::build_ellipsis_document())
    } else {
        rich_editor::RichEditor::new()
    };
    let mut app = app::DesktopParagraphDemo::new(catalog, rich);
    event_loop
        .run_app(&mut app)
        .map_err(|error| format!("paragraph-demo event loop failed: {error}"))
}
