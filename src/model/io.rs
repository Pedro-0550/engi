use std::array;

use tabled::{
    builder::Builder,
    grid::config::HorizontalLine,
    settings::{Alignment, Highlight, Modify, Style, Theme, object::Rows},
};

use crate::model::{
    InterfaceMeta, Model, ModelMeta,
    solve::{AssembledInterfaceSolution, AssembledModelSolution},
};

pub trait Exporter {
    fn export<M: Model>(&self, solution: AssembledModelSolution);
}

/* -------------------------------------------------------------------------- */

pub struct KicadExporter;
pub struct CsvExporter;
pub struct TerminalExporter;

impl Exporter for TerminalExporter {
    fn export<M: Model>(&self, solution: AssembledModelSolution) {
        let mut b = Builder::new();

        b.push_record(["Variable", "Value", "Unit", "Description"]);

        fn append_model(
            b: &mut Builder,
            sol: &AssembledModelSolution,
            meta: &ModelMeta,
            subheaders: &mut Vec<usize>,
        ) {
            subheaders.push(b.count_records());
            b.push_record(array::repeat::<_, 4>(format!(
                "{}: {}",
                sol.name, meta.ident
            )));

            for (qty, var_meta) in
                sol.variables.iter().zip(meta.variables.iter())
            {
                let prefixalized = qty.prefixalize();
                b.push_record([
                    var_meta.ident.to_owned(),
                    format!("{:.3}", prefixalized.value()),
                    prefixalized.unit().to_string(),
                    var_meta.desc.to_owned(),
                ]);
            }

            for (submodel_sol, (.., submeta)) in
                sol.submodels.iter().zip(meta.submodels.iter())
            {
                append_model(b, submodel_sol, submeta, subheaders);
            }

            for (interface_sol, (name, i_meta)) in
                sol.interfaces.iter().zip(meta.interfaces.iter())
            {
                append_interface(
                    b,
                    &format!("{}.{}", sol.name, name),
                    interface_sol,
                    i_meta,
                    subheaders,
                );
            }
        }

        fn append_interface(
            b: &mut Builder,
            name: &str,
            sol: &AssembledInterfaceSolution,
            meta: &InterfaceMeta,
            subheaders: &mut Vec<usize>,
        ) {
            subheaders.push(b.count_records());

            b.push_record(array::repeat::<_, 4>(format!(
                "{}: {}",
                name, meta.ident
            )));

            for (qty, conn_meta) in
                sol.connectors.iter().zip(meta.connectors.iter())
            {
                let prefixalized = qty.prefixalize();
                b.push_record([
                    conn_meta.ident.to_owned(),
                    format!("{:.3}", prefixalized.value()),
                    prefixalized.unit().to_string(),
                    conn_meta.desc.to_owned(),
                ]);
            }
        }

        let mut subheader_rows = Vec::new();
        append_model(&mut b, &solution, &M::meta(), &mut subheader_rows);

        let mut table = b.build();

        table.with(tabled::settings::Merge::horizontal());

        for &row in &subheader_rows {
            table.with(Modify::new(Rows::one(row)).with(Alignment::center()));
            table.with(Highlight::new(Rows::one(row)));
        }

        let mut theme = Theme::from_style(Style::rounded());

        for &row in &subheader_rows {
            theme.insert_horizontal_line(
                row,
                HorizontalLine::full('─', '┼', '├', '┤'),
            );
            theme.insert_horizontal_line(
                row + 1,
                HorizontalLine::full('─', '┼', '├', '┤'),
            );
        }

        table.with(theme);

        println!("{}", table)
    }
}

/* -------------------------------------------------------------------------- */

pub trait Importer {
    fn import<M: Model>(&self, model: &mut M);
}

pub struct CsvImporter;
pub struct TerminalImporter;
