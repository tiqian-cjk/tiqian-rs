// tiqian 桌面演示程序的字体目录与样张构造。
//
// 二进制入口在 `main.rs`，bench 复用这里的字体目录与样张。

pub mod font_backend;
pub mod rich_document;
#[cfg(feature = "editing")]
pub mod plain_editor_demo;
#[cfg(feature = "editing")]
pub mod rich_editor;
pub mod sample;
