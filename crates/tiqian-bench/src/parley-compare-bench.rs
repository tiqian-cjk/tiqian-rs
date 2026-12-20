//! 纯计时二进制：不安装计数分配器，避免分配计数影响 Parley / tiqian 的正式耗时。

fn main() {
    if let Err(error) = tiqian_bench::parley_compare::run_timing() {
        eprintln!("error: {error}");
        std::process::exit(2);
    }
}
