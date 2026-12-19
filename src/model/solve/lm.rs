// TODO : convert to wirtinger
/* --------------------------------- TRAITS --------------------------------- */

use std::fmt::Debug;

use ahash::AHashMap;
use itertools::Itertools;
use levenberg_marquardt::{
    LeastSquaresProblem, LevenbergMarquardt,
    TerminationReason::{self, NoImprovementPossible},
};
use nalgebra::{DMatrix, DVector, Dyn, Matrix, Normed, Owned, Vector, dvector};
use num::{
    Complex, Zero,
    complex::{Complex64, c64},
};
use rayon::iter::{
    IntoParallelIterator, IntoParallelRefIterator, ParallelIterator,
};

use crate::{
    core::value::{EQ_REL_TOL, Value},
    diff::CompiledWirtinger,
    expr::{Expr, imag, jit::CompiledExpr, real},
    model::{Variable, solve::Solver},
    symbol::Symbol,
};

/* -------------------------------- CONSTANTS ------------------------------- */

const IM_ZERO_TOL: f64 = 1e-16;

/* --------------------------------- STRUCTS -------------------------------- */

pub struct LmSolver;
pub struct LmProblem {
    residuals: Vec<CompiledExpr>,
    jacobian: Vec<Vec<CompiledWirtinger>>,
    x: DVector<Complex64>,
    symbols: Vec<Symbol>,
}

// /// Solves 1-variable blocks symbolically, by manipulating equations algebraically, obtaining exact solutions
// pub struct SymbolicSolver;

/* ---------------------------------- IMPLS --------------------------------- */

// impl NloptSolver {
//     pub fn new(algo: Algorithm) -> Self {
//         Self { algo }
//     }
// }

impl Solver for LmSolver {
    type Error = levenberg_marquardt::TerminationReason;

    fn solve(
        &self,
        residuals: Vec<Expr>,
        // constraints: Vec<Constraint>,
        guesses: &AHashMap<Variable, Value>,
    ) -> Result<Vec<(Variable, Value)>, Self::Error> {
        let mut symbols =
            residuals.iter().flat_map(|resid| resid.symbols()).collect_vec();

        symbols.sort();
        symbols.dedup();

        fn scale_and_start(
            guesses: &AHashMap<Variable, Value>,
            s: Symbol,
        ) -> (Complex<f64>, Complex<f64>) {
            let g = guesses
                .get(&Variable(s))
                .and_then(|x| x.as_scalar().copied())
                .unwrap_or(c64(1.0, 0.0));

            let scale_re = if g.re != 0.0 { g.re } else { 1.0 };
            let scale_im = if g.im != 0.0 { g.im } else { scale_re.abs() };

            (c64(scale_re, scale_im), c64(g.re / scale_re, g.im / scale_im))
        }

        let scale_bindings = symbols
            .iter()
            .map(|s| {
                let scale = scale_and_start(guesses, *s).0;

                (*s, real(s) * scale.re + imag(s) * scale.im * Complex::I)
            })
            .collect();

        let residuals = residuals
            .into_iter()
            .map(|resid| {
                resid.substituted(&scale_bindings).unwrap_or(resid).simplified()
            })
            .collect_vec();

        let jacobian: Vec<_> = residuals
            .par_iter()
            .map(|r| symbols.iter().map(|&s| r.diff(s).compile()).collect_vec())
            .collect();

        let compiled_residuals: Vec<_> =
            residuals.clone().into_par_iter().map(Expr::<!>::compile).collect();

        let problem = LmProblem {
            x: DVector::from_iterator(
                symbols.len(),
                symbols.iter().map(|s| scale_and_start(&guesses, *s).1),
            ),
            jacobian,
            residuals: compiled_residuals,
            symbols: symbols.clone(),
        };
        let (p, report) = LevenbergMarquardt::new()
            .with_ftol(1e-16)
            .with_xtol(1e-14)
            .with_gtol(1e-10)
            .with_patience(10000)
            .with_scale_diag(false)
            .minimize(problem);

        assert!(
            report.termination.was_successful(),
            "{:?}",
            &report.termination
        );

        assert!(
            report.objective_function.abs() < 1e-13,
            "{:.3e}",
            report.objective_function.abs()
        );

        let mut out: Vec<(Variable, Value)> = Vec::new();
        for (i, s) in symbols.into_iter().enumerate() {
            let scale = scale_and_start(guesses, s).0;

            let re = scale.re * p.x[i].re;
            let mut im = scale.im * p.x[i].im;

            if im.abs() <= IM_ZERO_TOL * re.abs().max(scale.re.abs()) {
                im = 0.0;
            }

            out.push((Variable(s), c64(re, im).into()))
        }

        Ok(out)
    }
}

impl LmProblem {
    fn evaluate(&self) -> DVector<f64> {
        DVector::from_iterator(
            self.residuals.len() * 2,
            self.residuals.iter().flat_map(|r| {
                let f_x = r
                    .eval(
                        &self
                            .symbols
                            .iter()
                            .copied()
                            .zip(self.x.iter().copied())
                            .collect(),
                    )
                    .into_scalar()
                    .unwrap();

                [f_x.re, f_x.im]
            }),
        )
    }
}

impl LeastSquaresProblem<f64, Dyn, Dyn> for LmProblem {
    type ResidualStorage = Owned<f64, Dyn>;
    type ParameterStorage = Owned<f64, Dyn>;
    type JacobianStorage = Owned<f64, Dyn, Dyn>;

    fn set_params(&mut self, p: &DVector<f64>) {
        for (i, x) in self.x.iter_mut().enumerate() {
            x.re = p[i * 2];
            x.im = p[i * 2 + 1];
        }
    }

    fn params(&self) -> DVector<f64> {
        DVector::from_iterator(
            self.x.len() * 2,
            self.x.iter().flat_map(|x| [x.re, x.im]),
        )
    }

    fn residuals(&self) -> Option<DVector<f64>> {
        let f = self.evaluate();
        println!("|f(x)| -> {}", f.norm());

        Some(f)
    }

    fn jacobian(&self) -> Option<DMatrix<f64>> {
        let env: AHashMap<_, _> =
            self.symbols.iter().copied().zip(self.x.iter().copied()).collect();
        let (m, n) = (self.residuals.len(), self.symbols.len());
        let mut j = DMatrix::zeros(2 * m, 2 * n);

        for k in 0..m {
            for s in 0..n {
                let w = &self.jacobian[k][s];
                let dz = w.dz.eval(&env).as_scalar().copied()?;
                let dzc = w.dz_conj.eval(&env).as_scalar().copied()?;
                let fx = dz + dzc;
                let fy = Complex64::I * (dz - dzc);
                j[(2 * k, 2 * s)] = fx.re;
                j[(2 * k, 2 * s + 1)] = fy.re;
                j[(2 * k + 1, 2 * s)] = fx.im;
                j[(2 * k + 1, 2 * s + 1)] = fy.im;
            }
        }
        Some(j)
    }
}
