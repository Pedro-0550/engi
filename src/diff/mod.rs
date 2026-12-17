use num::Zero;

use crate::{
    expr::{
        Expr, Operand,
        dag::{Leaf, Operation},
        domain::{Numeric, Real},
    },
    symbol::Symbol,
};

/* -------------------------------------------------------------------------- */

#[cfg(test)]
mod test;

/// Stores an expression's derivative w.r.t. a symbol and it's complex conjugate, which allows for non-holomorphic derivatives:
/// https://en.wikipedia.org/wiki/Wirtinger_derivatives
pub struct Wirtinger {
    dz: Expr,
    dz_conj: Expr,
}

impl Real {
    /// Takes the partial derivative of this expression, with respect to the given symbol.
    ///
    /// The derivative is simplified before being returned.
    ///
    /// # Examples
    /// ```
    /// symbols!(x, y);
    /// let expr = x.pow(2) + y.pow(2);
    /// assert_eq!(expr.diff(x), 2 * x);
    /// assert_eq!(expr.diff(y), 2 * y);
    /// ```
    pub fn diff(&self, wrt: Symbol) -> Real {
        let mut dx = Expr::new();

        let (_, du) = self.expr().fold(
            &mut (),
            |_, op, d_op| {
                (
                    op,
                    match d_op {
                        Operand::Leaf(leaf) => {
                            let ctx = dx.edit();
                            match leaf {
                                Leaf::Symbol(symbol) => {
                                    if wrt == *symbol {
                                        ctx.one()
                                    } else {
                                        ctx.zero()
                                    }
                                }
                                Leaf::Constant(_) => ctx.zero(),
                                Leaf::Quantity(_) => ctx.zero(),
                            }
                        }
                        Operand::Operation(operation) => match operation {
                            Operation::Add([(_, da), (_, db)]) => {
                                let ctx = dx.edit();
                                ctx.add(*da, *db)
                            }
                            Operation::Index { tensor: (_, d_tensor), at } => {
                                dx.edit().index(*d_tensor, at)
                            }
                            Operation::Mul([(a, da), (b, db)]) => {
                                let a = dx.import(self.expr(), *a);
                                let b = dx.import(self.expr(), *b);
                                let ctx = dx.edit();
                                ctx.add(ctx.mul(a, *db), ctx.mul(*da, b))
                            }
                            Operation::Min(_) => todo!(),
                            Operation::Max(_) => todo!(),

                            Operation::Sin((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.mul(*du, ctx.cos(u))
                            }
                            Operation::Cos((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.mul(*du, ctx.neg(ctx.sin(u)))
                            }
                            Operation::Tan((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(*du, ctx.pow(ctx.cos(u), ctx.qty(2)))
                            }

                            Operation::Asin((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    *du,
                                    ctx.sqrt(ctx.sub(
                                        ctx.one(),
                                        ctx.pow(u, ctx.qty(2)),
                                    )),
                                )
                            }
                            Operation::Acos((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    ctx.neg(*du),
                                    ctx.sqrt(ctx.sub(
                                        ctx.one(),
                                        ctx.pow(u, ctx.qty(2)),
                                    )),
                                )
                            }
                            Operation::Atan((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    *du,
                                    ctx.add(ctx.pow(u, ctx.qty(2)), ctx.one()),
                                )
                            }

                            Operation::Sinh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.mul(*du, ctx.cosh(u))
                            }
                            Operation::Cosh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.mul(*du, ctx.sinh(u))
                            }
                            Operation::Tanh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(*du, ctx.pow(ctx.cosh(u), ctx.qty(2)))
                            }

                            Operation::Asinh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    *du,
                                    ctx.sqrt(ctx.add(
                                        ctx.pow(u, ctx.qty(2)),
                                        ctx.one(),
                                    )),
                                )
                            }
                            Operation::Acosh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    *du,
                                    ctx.sqrt(ctx.sub(
                                        ctx.pow(u, ctx.qty(2)),
                                        ctx.one(),
                                    )),
                                )
                            }
                            Operation::Atanh((u, du)) => {
                                let u = dx.import(self.expr(), *u);
                                let ctx = dx.edit();
                                ctx.div(
                                    *du,
                                    ctx.sub(ctx.one(), ctx.pow(u, ctx.qty(2))),
                                )
                            }

                            Operation::Arg(_) => todo!(),
                            Operation::Conj(_) => todo!(),
                            Operation::Norm(_) => todo!(),
                            Operation::Sign(_) => dx.edit().zero(),
                            Operation::Real((u, du)) => {
                                match self.expr().domain_of(*u).numeric() {
                                    Numeric::Real => *du,
                                    Numeric::Imag => dx.edit().zero(),
                                    Numeric::Complex => unreachable!(),
                                }
                            }

                            Operation::Imag((u, du)) => {
                                match self.expr().domain_of(*u).numeric() {
                                    Numeric::Imag => *du,
                                    Numeric::Real => dx.edit().zero(),
                                    Numeric::Complex => unreachable!(),
                                }
                            }

                            Operation::Pow {
                                base: (base, d_base),
                                exp: (exp, d_exp),
                            } => {
                                let base = dx.import(self.expr(), *base);
                                let exp = dx.import(self.expr(), *exp);
                                let ctx = dx.edit();
                                if *d_exp == ctx.zero() {
                                    ctx.mul(
                                        exp,
                                        ctx.mul(
                                            ctx.pow(
                                                base,
                                                ctx.sub(exp, ctx.qty(1)),
                                            ),
                                            *d_base,
                                        ),
                                    )
                                } else {
                                    ctx.mul(
                                        ctx.pow(base, exp),
                                        ctx.add(
                                            ctx.div(
                                                ctx.mul(*d_base, exp),
                                                base,
                                            ),
                                            ctx.mul(*d_exp, ctx.ln(base)),
                                        ),
                                    )
                                }
                            }

                            Operation::Log {
                                base: (base, d_base),
                                arg: (arg, d_arg),
                            } => {
                                let base = dx.import(self.expr(), *base);
                                let arg = dx.import(self.expr(), *arg);
                                let ctx = dx.edit();
                                if *d_base == ctx.zero() {
                                    ctx.div(*d_arg, ctx.mul(arg, ctx.ln(base)))
                                } else {
                                    ctx.div(
                                        ctx.sub(
                                            ctx.mul(
                                                ctx.div(*d_arg, arg),
                                                ctx.ln(base),
                                            ),
                                            ctx.mul(
                                                ctx.div(*d_base, base),
                                                ctx.ln(arg),
                                            ),
                                        ),
                                        ctx.pow(ctx.ln(base), ctx.qty(2)),
                                    )
                                }
                            }

                            Operation::Atan2 { x: (a, da), y: (b, db) } => {
                                let a = dx.import(self.expr(), *a);
                                let b = dx.import(self.expr(), *b);
                                let ctx = dx.edit();
                                ctx.div(
                                    ctx.sub(ctx.mul(a, *db), ctx.mul(b, *da)),
                                    ctx.add(
                                        ctx.pow(a, ctx.qty(2)),
                                        ctx.pow(b, ctx.qty(2)),
                                    ),
                                )
                            }

                            Operation::Transpose(_) => todo!(),
                            Operation::Det(_) => todo!(),
                            Operation::Rank(_) => todo!(),
                            Operation::Trace(_) => todo!(),
                            Operation::Conditional {
                                cond: _,
                                pass: (_pass, _d_pass),
                                fail: (_, _d_fail),
                            } => {
                                todo!()
                            }
                        },
                        Operand::Matrix(m) => {
                            dx.push(Operand::Matrix(m.map(|(_el, d_el)| *d_el)))
                        }
                        Operand::Wildcard(never) => never,
                    },
                )
            },
            |_, _, _| (),
        );

        dx.set_root(du);
        Real::new(dx.simplified()).unwrap()
    }
}
