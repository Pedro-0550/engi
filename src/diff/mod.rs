use num::Zero;

use crate::{
    expr::{
        Expr, Operand,
        dag::{Leaf, Operation},
        jit::CompiledExpr,
    },
    symbol::Symbol,
};

/* -------------------------------------------------------------------------- */

#[cfg(test)]
mod test;

/// A Wirtinger derivative. Stores the derivative of an expression 'f' w.r.t. a symbol 'z' and it's complex conjugate 'z_conj', which allows for non-holomorphic derivatives:
/// https://en.wikipedia.org/wiki/Wirtinger_derivatives
pub struct Wirtinger {
    dz: Expr,
    dz_conj: Expr,
}

pub struct CompiledWirtinger {
    pub dz: CompiledExpr,
    pub dz_conj: CompiledExpr,
}

impl Wirtinger {
    pub fn compile(self) -> CompiledWirtinger {
        CompiledWirtinger {
            dz: self.dz.compile(),
            dz_conj: self.dz_conj.compile(),
        }
    }
}

impl Expr {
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
    pub fn diff(&self, wrt: Symbol) -> Wirtinger {
        let mut working = Expr::new();

        let (_, dz, dz_conj) = self.fold(
            &mut working.edit(),
            |ctx, op, d_op| {
                let (d_op, d_op_conj) = match d_op {
                    Operand::Leaf(l) => match l {
                        Leaf::Symbol(symbol) => {
                            if wrt == *symbol {
                                (ctx.one(), ctx.zero())
                            } else {
                                (ctx.zero(), ctx.zero())
                            }
                        }
                        Leaf::Constant(constant) => (ctx.zero(), ctx.zero()),
                        Leaf::Quantity(quantity) => (ctx.zero(), ctx.zero()),
                    },
                    Operand::Matrix(_) => todo!(),
                    Operand::Operation(o) => match o {
                        Operation::Add(
                            [(_, da, da_conj), (_, db, db_conj)],
                        ) => (ctx.add(*da, *db), ctx.add(*da_conj, *db_conj)),
                        Operation::Mul(
                            [(a, da, da_conj), (b, db, db_conj)],
                        ) => {
                            let a = ctx.import(self, *a);
                            let b = ctx.import(self, *b);
                            (
                                ctx.add(ctx.mul(a, *db), ctx.mul(*da, b)),
                                ctx.add(
                                    ctx.mul(a, *db_conj),
                                    ctx.mul(*da_conj, b),
                                ),
                            )
                        }
                        Operation::Min(_) => todo!(),
                        Operation::Max(_) => todo!(),
                        Operation::Sin((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            (
                                ctx.mul(ctx.cos(u), *du),
                                ctx.mul(ctx.cos(u), *du_conj),
                            )
                        }
                        Operation::Cos((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            (
                                ctx.mul(ctx.neg(ctx.sin(u)), *du),
                                ctx.mul(ctx.neg(ctx.sin(u)), *du_conj),
                            )
                        }
                        Operation::Tan((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);

                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.pow(ctx.cos(u), ctx.qty(2)),
                            );
                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Asin((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);

                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.sqrt(
                                    ctx.sub(ctx.one(), ctx.pow(u, ctx.qty(2))),
                                ),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Acos((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            let df_u = ctx.div(
                                ctx.neg_one(),
                                ctx.sqrt(
                                    ctx.sub(ctx.one(), ctx.pow(u, ctx.qty(2))),
                                ),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Atan((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.add(ctx.one(), ctx.pow(u, ctx.qty(2))),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Atan2 { x, y } => todo!(),
                        Operation::Sinh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            (
                                ctx.mul(ctx.cosh(u), *du),
                                ctx.mul(ctx.cosh(u), *du_conj),
                            )
                        }
                        Operation::Cosh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            (
                                ctx.mul(ctx.sinh(u), *du),
                                ctx.mul(ctx.sinh(u), *du_conj),
                            )
                        }
                        Operation::Tanh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);

                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.pow(ctx.cosh(u), ctx.qty(2)),
                            );
                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Asinh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);

                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.sqrt(
                                    ctx.add(ctx.one(), ctx.pow(u, ctx.qty(2))),
                                ),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Acosh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.sqrt(
                                    ctx.sub(ctx.pow(u, ctx.qty(2)), ctx.one()),
                                ),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Atanh((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            let df_u = ctx.div(
                                ctx.one(),
                                ctx.sub(ctx.one(), ctx.pow(u, ctx.qty(2))),
                            );

                            (ctx.mul(df_u, *du), ctx.mul(df_u, *du_conj))
                        }
                        Operation::Arg((u, du, du_conj)) => {
                            let u = ctx.import(self, *u);
                            let u_conj = ctx.conj(u);

                            let two_i = ctx.mul(ctx.qty(2), ctx.i());

                            let dz = ctx.sub(
                                ctx.div(*du, u),
                                ctx.div(ctx.conj(*du_conj), u_conj),
                            );

                            let dz_conj = ctx.sub(
                                ctx.div(*du_conj, u),
                                ctx.div(ctx.conj(*du), u_conj),
                            );

                            (ctx.div(dz, two_i), ctx.div(dz_conj, two_i))
                        }
                        Operation::Conj((_, du, du_conj)) => {
                            (ctx.conj(*du_conj), ctx.conj(*du))
                        }
                        Operation::Real((_, du, du_conj)) => (
                            ctx.div(
                                ctx.add(*du, ctx.conj(*du_conj)),
                                ctx.qty(2),
                            ),
                            ctx.div(
                                ctx.add(*du_conj, ctx.conj(*du)),
                                ctx.qty(2),
                            ),
                        ),
                        Operation::Imag((_, du, du_conj)) => {
                            let two_i = ctx.mul(ctx.qty(2), ctx.i());

                            (
                                ctx.div(
                                    ctx.sub(*du, ctx.conj(*du_conj)),
                                    two_i,
                                ),
                                ctx.div(
                                    ctx.sub(*du_conj, ctx.conj(*du)),
                                    two_i,
                                ),
                            )
                        }
                        Operation::Norm(_) => todo!(),
                        Operation::Sign(_) => todo!(),
                        Operation::Pow {
                            base: (base, d_base, d_base_conj),
                            exp: (exp, d_exp, d_exp_conj),
                        } => {
                            let base = ctx.import(self, *base);
                            let exp = ctx.import(self, *exp);

                            let pow = ctx.pow(base, exp);

                            let dz = ctx.mul(
                                pow,
                                ctx.add(
                                    ctx.div(ctx.mul(*d_base, exp), base),
                                    ctx.mul(*d_exp, ctx.ln(base)),
                                ),
                            );

                            let dz_conj = ctx.mul(
                                pow,
                                ctx.add(
                                    ctx.div(ctx.mul(*d_base_conj, exp), base),
                                    ctx.mul(*d_exp_conj, ctx.ln(base)),
                                ),
                            );

                            (dz, dz_conj)
                        }
                        Operation::Log {
                            base: (base, d_base, d_base_conj),
                            arg: (arg, d_arg, d_arg_conj),
                        } => {
                            let base = ctx.import(self, *base);
                            let arg = ctx.import(self, *arg);

                            let ln_base = ctx.ln(base);
                            let ln_arg = ctx.ln(arg);
                            let denom = ctx.pow(ln_base, ctx.qty(2));

                            let dz = ctx.div(
                                ctx.sub(
                                    ctx.mul(ctx.div(*d_arg, arg), ln_base),
                                    ctx.mul(ctx.div(*d_base, base), ln_arg),
                                ),
                                denom,
                            );

                            let dz_conj = ctx.div(
                                ctx.sub(
                                    ctx.mul(ctx.div(*d_arg_conj, arg), ln_base),
                                    ctx.mul(
                                        ctx.div(*d_base_conj, base),
                                        ln_arg,
                                    ),
                                ),
                                denom,
                            );

                            (dz, dz_conj)
                        }
                        Operation::Transpose(_) => todo!(),
                        Operation::Det(_) => todo!(),
                        Operation::Rank(_) => todo!(),
                        Operation::Trace(_) => todo!(),
                        Operation::Index { tensor, at } => todo!(),
                        Operation::Conditional { cond, pass, fail } => {
                            todo!()
                        }
                    },
                    Operand::Wildcard(_) => unreachable!(),
                };
                (op, d_op, d_op_conj)
            },
            |_, _, _| (),
        );

        let mut dz_expr = Expr::new();
        let mut dz_conj_expr = Expr::new();

        let dz_root = dz_expr.import(&working, dz);
        dz_expr.set_root(dz_root);

        let dz_conj_root = dz_conj_expr.import(&working, dz_conj);
        dz_conj_expr.set_root(dz_conj_root);

        Wirtinger {
            dz: dz_expr.simplified(),
            dz_conj: dz_conj_expr.simplified(),
        }
    }
}
