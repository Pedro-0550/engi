use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use engi::{
    expr::{cos, cosh, domain::Real, ln, log, sin, sinh, tan},
    symbol::Symbol,
    symbols,
};
use num::pow::Pow;

fn small_expr(c: &mut Criterion) {
    c.bench_function("partial of small expr", |b| {
        symbols!(x, y);

        let f_of_xy =
            Real::new((x.pow(2) + y) * sin(x * y) * ln(x / y)).unwrap();

        b.iter(|| black_box(f_of_xy.diff(x)))
    });
}

fn large_expr(c: &mut Criterion) {
    c.bench_function("partial of large expr", |b| {
        symbols!(x, y);

        let f_of_xy = Real::new(
            (x.pow(3) + 2.0 * x * y + y.pow(2) + 1.0)
                * sin(x * y + x.pow(2))
                * cos(y.pow(2) + x)
                * ln((x.pow(2) + y.pow(2) + 1.0) / (x + y))
                + ((x + 1.0).pow(y)) * sinh(x * y) * cosh(x.pow(2) - y)
                + (x.pow(2) * y + x * y.pow(2) + 1.0)
                    * log(x + y, x.pow(2) + y + 1.0)
                    * tan(x * y),
        )
        .unwrap();

        b.iter(|| black_box(f_of_xy.diff(x)))
    });
}

criterion_group!(diff, large_expr, small_expr);
criterion_main!(diff);
