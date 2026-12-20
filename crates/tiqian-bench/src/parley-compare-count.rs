//! 分配与后端调用计数二进制；该模式的时间不用于性能比较。

#[global_allocator]
static GLOBAL: tiqian_bench::parley_compare::CountingAllocator =
    tiqian_bench::parley_compare::CountingAllocator;

fn main() {
    if let Err(error) = tiqian_bench::parley_compare::run_counts() {
        eprintln!("error: {error}");
        std::process::exit(2);
    }
}
