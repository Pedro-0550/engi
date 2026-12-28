use std::{any::type_name_of_val, error::Error, fmt::Debug};

use ahash::AHashMap;
#[cfg(not(feature = "simplelog"))]
use log::{error, info};
#[cfg(feature = "simplelog")]
use simplelog::{error, info};

use crate::{
    core::value::Value,
    expr::Expr,
    model::{
        Associated, Condition, Model, ModelBuilder, System, Variable,
        io::Exporter,
    },
    unit::Quantity,
};

pub mod lm;

pub struct Solution<S: Solver> {
    pub x: Vec<(Variable, Value)>,
    pub err: Option<S::Error>,
}

pub trait Solver: Sized {
    type Error: Error;

    fn solve(
        &self,
        residuals: Vec<Expr>,
        guesses: &AHashMap<Variable, Value>,
    ) -> Solution<Self>;
}

/* -------------------------------------------------------------------------- */

pub trait InterfaceSolution {
    fn disassemble(assembled: AssembledInterfaceSolution) -> Self;
    // fn collect_sections(
    //     &self,
    //     into: &mut Vec<(String, Vec<[String; 3]>)>,
    //     name: String,
    // );
}

#[derive(Debug, PartialEq, Clone, Default)]
pub struct AssembledInterfaceSolution {
    pub connectors: Vec<Quantity>,
}

/* -------------------------------------------------------------------------- */

#[derive(Debug, PartialEq, Clone, Default)]
pub struct AssembledModelSolution {
    pub name: String,
    pub variables: Vec<Quantity>,
    pub interfaces: Vec<AssembledInterfaceSolution>,
    pub submodels: Vec<AssembledModelSolution>,
}

pub trait ModelSolution {
    fn disassemble(assembled: AssembledModelSolution) -> Self;

    // fn table(&self) -> Table;
    // fn collect_sections(&self, into: &mut Vec<(String, Vec<[String; 3]>)>);
}

/* -------------------------------------------------------------------------- */

pub struct SolvedSystem {
    models: Vec<AssembledModelSolution>,
}

impl SolvedSystem {
    fn get_assembled<'s, B: ModelBuilder>(
        &self,
        builder: B,
    ) -> AssembledModelSolution {
        let mut current = &self.models;
        let path = builder.path();
        let mut iter = path.0.iter();

        for component in iter.by_ref().take(path.0.len() - 1) {
            current = &current[*component].submodels;
        }

        let sol = &current[*iter.next().unwrap()];
        sol.clone()
    }

    pub fn get<'s, B: ModelBuilder>(
        &self,
        builder: B,
    ) -> <B::Builds as Model>::Solution {
        <B::Builds as Model>::Solution::disassemble(self.get_assembled(builder))
    }

    pub fn export<'s, B: ModelBuilder>(
        &self,
        builder: B,
        exporter: impl Exporter,
    ) {
        let sol = self.get_assembled(builder);
        exporter.export::<B::Builds>(sol);
    }
}

/* -------------------------------------------------------------------------- */

impl System {
    pub fn solve(&self, solver: impl Solver) -> SolvedSystem {
        let mut knowns = AHashMap::new();
        let mut guesses = AHashMap::new();

        for (id, assoc) in self.var_association.borrow().iter() {
            let var = self.model(&id.path).variables[id.idx];

            match assoc {
                Associated::Guess(quantity) => {
                    guesses.insert(var, quantity.value().clone());
                }
                Associated::Binding(expr) => {
                    if let Some(c) =
                        try { expr.as_single()?.as_leaf()?.as_constant()? }
                    {
                        knowns.insert(var, c.quantity().value().clone());
                    } else if let Some(qty) =
                        try { expr.as_single()?.as_leaf()?.as_quantity()? }
                    {
                        knowns.insert(var, qty.value().clone());
                    }
                }
            }
        }

        for (id, assoc) in self.conn_association.borrow().iter() {
            let conn = self.model(&id.interface.path).interfaces
                [id.interface.idx]
                .connectors[id.idx];

            match assoc {
                Associated::Guess(quantity) => {
                    guesses.insert(conn.variable, quantity.value().clone());
                }
                Associated::Binding(expr) => {
                    if let Some(c) =
                        try { expr.as_single()?.as_leaf()?.as_constant()? }
                    {
                        knowns.insert(
                            conn.variable,
                            c.quantity().value().clone(),
                        );
                    } else if let Some(qty) =
                        try { expr.as_single()?.as_leaf()?.as_quantity()? }
                    {
                        knowns.insert(conn.variable, qty.value().clone());
                    }
                }
            }
        }

        let models = self.models.clone().into_inner();
        let compiled = self.clone().compile();

        for mut block in compiled.blocks.into_iter().rev() {
            info!(
                "Starting work on new block with <green>{}</> equations",
                block.len()
            );

            let bindings = knowns
                .iter()
                .map(|(var, val)| (var.0, val.clone().into()))
                .collect();

            info!("Simplifying");

            block.retain_mut(|resid| {
                if let Some(subbed) = resid.substituted(&bindings) {
                    *resid = subbed;
                }

                resid.simplified() != Expr::from(0.0)
            });

            if block.is_empty() {
                info!("Block is <red>empty</> after simplification, skipping");

                continue;
            } else {
                info!(
                    "<green>{}</> equations after simplification",
                    block.len()
                );
            }

            if block.iter().map(|resid| resid.symbols()).flatten().count() == 0
            {
                // Found a block that has equations but relates no symbols.
                // This indicates a soundness hole in the solver, as residuals equal to 0 are removed before checking.
                // If there is some residual function left that is a constant != 0, its unsolvable
                // Unsolvability is checked by bipartite matching so this is a soundness issue
                // this actualyl happened once which is why i check it lol
                panic!("This should never happen")
            }

            info!("Starting solver, using {}", type_name_of_val(&solver));

            let solution = solver.solve(block, &guesses);

            if let Some(e) = solution.err {
                error!("Solver failed! Stopped at:");
                for (Variable(s), x_i) in solution.x {
                    error!("{s} => {x_i:.3e}");
                }
                error!("Solver failed with error `{e}`");
                panic!()
            }

            info!("Solver done");
            knowns.extend(solution.x);

            // propagate solutions over equality connectors
            for (a, adj) in &*self.adjacency.borrow() {
                for (i, a_conn) in self.model(&a.path).interfaces[a.idx]
                    .connectors
                    .iter()
                    .enumerate()
                {
                    if a_conn.condition != Condition::Equal {
                        continue;
                    }

                    let Some(known) = knowns.get(&a_conn.variable).cloned()
                    else {
                        continue;
                    };

                    for b in adj {
                        let b_conn = &self.model(&b.path).interfaces[b.idx]
                            .connectors[i];
                        knowns.insert(b_conn.variable, known.clone());
                    }
                }
            }
        }

        let mut solved = SolvedSystem { models: Vec::new() };

        for model in models {
            solved.models.push(model.solution(&knowns));
        }

        solved
    }
}
