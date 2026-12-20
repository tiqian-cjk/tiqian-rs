//! 基准与探针程序共享的模块。
//!
//! `parley-compare-*` 两个二进制共用本模块；计时二进制不安装计数分配器，
//! 计数二进制使用 `CountingAllocator`，以保证计时运行没有分配器原子计数开销。

pub mod parley_compare;
