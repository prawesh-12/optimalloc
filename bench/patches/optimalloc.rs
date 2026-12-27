//! optimalloc.

#![allow(unknown_lints)]
#![allow(
    benchmark_allocator,
    reason = "each binary measures the allocator it is named after"
)]

mod common;

#[global_allocator]
static GLOBAL: optimalloc::Optimalloc = optimalloc::Optimalloc;

fn main() {
    common::run("optimalloc");
}
