// TODO: convert to use complex directly from cmath
use std::mem;

use ahash::AHashMap;
use cranelift::{
    codegen::{
        ir::{
            AbiParam, FuncRef, InstBuilder, MemFlagsData, UserFuncName,
            types::F64,
        },
        settings::{self, Configurable},
    },
    frontend::{FunctionBuilder, FunctionBuilderContext},
    jit::{JITBuilder, JITModule},
    module::{Linkage, Module, default_libcall_names},
    prelude::Value,
};
use itertools::Itertools;
use num::complex::Complex64;

use crate::{
    core::value,
    expr::{
        Expr, Operand,
        dag::{Leaf, Operation},
    },
    symbol::Symbol,
};

/* -------------------------------------------------------------------------- */

pub struct CompiledExpr {
    // Safety: this pointer is valid as long as JITModule is still alive
    func: unsafe extern "C" fn(*const f64, *mut f64),
    args: Vec<Symbol>,
    // We need to keep module alive for as long as the
    // compiled expr, otherwise the JIT memory is dropped
    #[allow(unused)]
    module: JITModule,
}

/* -------------------------------------------------------------------------- */

impl Expr {
    /// Compiles this realized expression into a JIT-compiled program, to allow fast evaluations.
    ///
    /// # Panics
    /// Panics if the host machine does not support cranelift's JIT compilation
    pub fn compile(self) -> CompiledExpr {
        let mut flag_builder = settings::builder();
        flag_builder.set("use_colocated_libcalls", "false").unwrap();
        flag_builder.set("is_pic", "false").unwrap();
        flag_builder.set("opt_level", "speed_and_size").unwrap();
        flag_builder.set("enable_verifier", "true").unwrap();

        let isa_builder = cranelift::native::builder().unwrap_or_else(|msg| {
            panic!("Host machine does not support JIT: {msg}");
        });

        let isa =
            isa_builder.finish(settings::Flags::new(flag_builder)).unwrap();
        let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
        MathFns::add_symbols(&mut builder);

        let mut module = JITModule::new(builder);

        let mut ctx = module.make_context();
        let mut func_ctx = FunctionBuilderContext::new();

        let mut eval_sig = module.make_signature();
        eval_sig.call_conv = module.target_config().default_call_conv;
        eval_sig
            .params
            .push(AbiParam::new(module.target_config().pointer_type()));
        eval_sig
            .params
            .push(AbiParam::new(module.target_config().pointer_type())); // output

        let eval_func =
            module.declare_function("eval", Linkage::Local, &eval_sig).unwrap();

        ctx.func.signature = eval_sig;
        ctx.func.name = UserFuncName::user(0, eval_func.as_u32());

        let mut args = self.symbols().collect_vec();
        args.sort();
        args.dedup();

        let mut bcx = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
        let block = bcx.create_block();

        bcx.switch_to_block(block);
        bcx.append_block_params_for_function_params(block);

        let fns = MathFns::new(&mut module, &mut bcx);

        let symbols_ptr = bcx.block_params(block)[0];
        let output_ptr = bcx.block_params(block)[1];
        let symbols: AHashMap<_, _> = args
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    *s,
                    (
                        bcx.ins().load(
                            F64,
                            MemFlagsData::new().with_aligned(),
                            symbols_ptr,
                            (i * 16) as i32,
                        ),
                        bcx.ins().load(
                            F64,
                            MemFlagsData::new().with_aligned(),
                            symbols_ptr,
                            (i * 16 + 8) as i32,
                        ),
                    ),
                )
            })
            .collect();

        let (re, im) = self.fold(&mut bcx, |bcx, _, folded| match folded {
            Operand::Leaf(leaf) => match leaf {
                Leaf::Symbol(symbol) => {
                    symbols.get(symbol).copied().unwrap()
                }
                Leaf::Constant(constant) => {
                    let qty = constant
                        .quantity()
                        .value()
                        .clone()
                        .into_scalar()
                        .unwrap();

                    (bcx.ins().f64const(qty.re), bcx.ins().f64const(qty.im))
                }
                Leaf::Quantity(quantity) => {
                    let qty = quantity
                        .clone()
                        .value()
                        .clone()
                        .into_scalar()
                        .unwrap();
                    (bcx.ins().f64const(qty.re), bcx.ins().f64const(qty.im))
                }
            },
            Operand::Matrix(_) => panic!(
                "Only scalar expressions can be compiled.
                The fact a matrix is present here indicates a soundness issue in scalarize."
            ),
            Operand::Operation(operation) => match operation {
                Operation::Add([(a_re, a_im), (b_re, b_im)]) => (bcx.ins().fadd(*a_re, *b_re), bcx.ins().fadd(*a_im, *b_im)),
                Operation::Mul([(a_re, a_im), (b_re, b_im)]) => {
                    let ac = bcx.ins().fmul(*a_re, *b_re);
                    let bd = bcx.ins().fmul(*a_im, *b_im);

                    let ad = bcx.ins().fmul(*a_re, *b_im);
                    let bc = bcx.ins().fmul(*a_im, *b_re);

                    (bcx.ins().fsub(ac, bd), bcx.ins().fadd(ad, bc))
                },
                Operation::Min([(a_re, a_im), (b_re, b_im)]) => (bcx.ins().fmin(*a_re, *b_re), bcx.ins().fmin(*a_im, *b_im)),
                Operation::Max([(a_re, a_im), (b_re, b_im)]) => (bcx.ins().fmax(*a_re, *b_re), bcx.ins().fmax(*a_im, *b_im)),
                Operation::Sin((re, im)) => fns.sin(bcx, *re, *im),
                Operation::Cos((re, im)) => fns.cos(bcx, *re, *im),
                Operation::Tan((re, im)) => fns.tan(bcx, *re, *im),
                Operation::Asin((re, im)) => fns.asin(bcx, *re, *im),
                Operation::Acos((re, im)) => fns.acos(bcx, *re, *im),
                Operation::Atan((re, im)) => fns.atan(bcx, *re, *im),
                Operation::Sinh((re, im)) => fns.sinh(bcx, *re, *im),
                Operation::Cosh((re, im)) => fns.cosh(bcx, *re, *im),
                Operation::Tanh((re, im)) => fns.tanh(bcx, *re, *im),
                Operation::Asinh((re, im)) => fns.asinh(bcx, *re, *im),
                Operation::Acosh((re, im)) => fns.acosh(bcx, *re, *im),
                Operation::Atanh((re, im)) => fns.atanh(bcx, *re, *im),
                Operation::Conj((re, im)) => (*re, bcx.ins().fneg(*im)),
                Operation::Arg((re, im)) => (fns.arg(bcx, *re, *im), bcx.ins().f64const(0.0)),
                Operation::Norm((re, im)) => (fns.norm(bcx, *re, *im), bcx.ins().f64const(0.0)),
                Operation::Sign((re, im)) => todo!(),
                Operation::Real((re, im)) => (*re, bcx.ins().f64const(0.0)),
                Operation::Imag((re, im)) => (*im, bcx.ins().f64const(0.0)),
                Operation::Pow { base: (base_re, base_im), exp: (exp_re, exp_im) } => fns.powc(bcx, *base_re, *base_im, *exp_re, *exp_im),
                Operation::Log { base: (base_re, base_im), arg: (arg_re, arg_im) } => {
                    let (a_re, a_im) = fns.ln(bcx, *arg_re, *arg_im);
                    let (b_re, b_im) = fns.ln(bcx, *base_re, *base_im);
                    fns.div(bcx, a_re, a_im, b_re, b_im)
                }
                Operation::Atan2 { x, y } => todo!(),
                Operation::Transpose(_) => todo!(),
                Operation::Det(_) => todo!(),
                Operation::Rank(_) => todo!(),
                Operation::Trace(_) => todo!(),
                Operation::Conditional { cond: _, pass: _, fail: _ } => {
                    todo!()
                }
                Operation::Index { tensor, at } => todo!(),
            },
        }, |_bcx, _, _c| todo!());

        bcx.ins().store(MemFlagsData::trusted(), re, output_ptr, 0);
        bcx.ins().store(
            MemFlagsData::trusted(),
            im,
            output_ptr,
            size_of::<f64>() as i32,
        );

        bcx.ins().return_(&[]);
        bcx.seal_all_blocks();
        bcx.finalize(module.target_config());

        module.define_function(eval_func, &mut ctx).unwrap();
        module.clear_context(&mut ctx);
        module.finalize_definitions().unwrap();

        let eval_ptr = unsafe {
            mem::transmute::<_, extern "C" fn(*const f64, *mut f64)>(
                module.get_finalized_function(eval_func),
            )
        };

        CompiledExpr { args, func: eval_ptr, module }
    }
}

impl CompiledExpr {
    pub fn eval(&self, bindings: &AHashMap<Symbol, Complex64>) -> value::Value {
        let assembled_args = self
            .args
            .iter()
            .flat_map(|s| [bindings[s].re, bindings[s].im])
            .collect_vec();

        let mut output = [0.0_f64; 2];

        unsafe {
            (self.func)(assembled_args.as_ptr(), output.as_mut_ptr());
        }

        Complex64::new(output[0], output[1]).into()
    }

    pub fn eval_realized(
        &self,
        bindings: &AHashMap<Symbol, f64>,
    ) -> value::Value {
        let assembled_args =
            self.args.iter().map(|s| *bindings.get(s).unwrap()).collect_vec();

        let mut output = [0.0_f64; 2];

        unsafe {
            (self.func)(assembled_args.as_ptr(), output.as_mut_ptr());
        }

        Complex64::new(output[0], output[1]).into()
    }
}

/* -------------------------------------------------------------------------- */

use num::complex::c64;

macro_rules! impl_math_fns {
    ($($unary:ident),*; $($binary:ident),*; $($unary_to_r:ident),*) => {
        struct MathFns {
            $($unary: FuncRef,)*
            $($unary_to_r: FuncRef,)*
            $($binary: FuncRef,)*
        }
            $(unsafe extern "C" fn $unary(re: f64, im: f64) -> (f64, f64) {
                let z = c64(re, im).$unary();
                (z.re, z.im)
            })*

            $(unsafe extern "C" fn $unary_to_r(re: f64, im: f64) -> f64 {
                let x = c64(re, im).$unary_to_r();
                x
            })*

            $(unsafe extern "C" fn $binary(a_re: f64, a_im: f64, b_re: f64, b_im: f64) -> (f64, f64) {
                let z = c64(a_re, a_im).$binary(c64(b_re, b_im));
                (z.re, z.im)
            })*


        impl MathFns{
            fn div(
                &self,
                bcx: &mut FunctionBuilder<'_>,
                a_re: Value,
                a_im: Value,
                b_re: Value,
                b_im: Value,
            ) -> (Value, Value) {
                let ac = bcx.ins().fmul(a_re, b_re);
                let bd = bcx.ins().fmul(a_im, b_im);

                let bc = bcx.ins().fmul(a_im, b_re);
                let ad = bcx.ins().fmul(a_re, b_im);

                let cc = bcx.ins().fmul(b_re, b_re);
                let dd = bcx.ins().fmul(b_im, b_im);

                let denom = bcx.ins().fadd(cc, dd);

                let re_num = bcx.ins().fadd(ac, bd);
                let im_num = bcx.ins().fsub(bc, ad);

                (
                    bcx.ins().fdiv(re_num, denom),
                    bcx.ins().fdiv(im_num, denom),
                )
            }

            $(
                fn $unary(&self, bcx: &mut FunctionBuilder<'_>, re: Value, im: Value) -> (Value, Value) {
                    let call = bcx.ins().call(self.$unary, &[re, im]);
                    let z = bcx.inst_results(call);
                    (z[0], z[1])
                }
            )*

            $(
                fn $unary_to_r(&self, bcx: &mut FunctionBuilder<'_>, re: Value, im: Value) -> Value {
                    let call = bcx.ins().call(self.$unary_to_r, &[re, im]);
                    bcx.inst_results(call)[0]
                }
            )*

            $(
                fn $binary(&self, bcx: &mut FunctionBuilder<'_>, a_re: Value, a_im: Value, b_re: Value, b_im: Value) -> (Value, Value) {
                    let call = bcx.ins().call(self.$binary, &[a_re, a_im, b_re, b_im]);
                    let z = bcx.inst_results(call);
                    (z[0], z[1])
                }
            )*


            fn add_symbols(builder: &mut JITBuilder) {
                $(builder.symbol(concat!("engi_", stringify!($unary)), $unary as *const u8);)*
                $(builder.symbol(concat!("engi_", stringify!($unary_to_r)), $unary_to_r as *const u8);)*

                $(builder.symbol(concat!("engi_", stringify!($binary)), $binary as *const u8);)*
            }

            fn new(module: &mut JITModule, bcx: &mut FunctionBuilder<'_>) -> Self {
                let default_call_conv = module.target_config().default_call_conv;

                let mut unary_sig = module.make_signature();
                unary_sig.call_conv = default_call_conv;
                unary_sig.params.push(AbiParam::new(F64));
                unary_sig.params.push(AbiParam::new(F64));

                unary_sig.returns.push(AbiParam::new(F64));
                unary_sig.returns.push(AbiParam::new(F64));

                let mut binary_sig = module.make_signature();
                binary_sig.call_conv = default_call_conv;
                binary_sig.params.push(AbiParam::new(F64));
                binary_sig.params.push(AbiParam::new(F64));
                binary_sig.params.push(AbiParam::new(F64));
                binary_sig.params.push(AbiParam::new(F64));
                binary_sig.returns.push(AbiParam::new(F64));
                binary_sig.returns.push(AbiParam::new(F64));

                let mut unary_to_r_sig = module.make_signature();
                unary_to_r_sig.call_conv = default_call_conv;
                unary_to_r_sig.params.push(AbiParam::new(F64));
                unary_to_r_sig.params.push(AbiParam::new(F64));
                unary_to_r_sig.returns.push(AbiParam::new(F64));

                Self {
                    $(
                    $unary: {
                        let $unary = module
                            .declare_function(concat!("engi_", stringify!($unary)), Linkage::Import, &unary_sig)
                            .unwrap();
                        module.declare_func_in_func($unary, bcx.func)
                    },
                    )*

                    $(
                    $unary_to_r: {
                        let $unary_to_r = module
                            .declare_function(concat!("engi_", stringify!($unary_to_r)), Linkage::Import, &unary_to_r_sig)
                            .unwrap();
                        module.declare_func_in_func($unary_to_r, bcx.func)
                    },
                    )*

                    $(
                    $binary: {
                        let $binary = module
                            .declare_function(concat!("engi_", stringify!($binary)), Linkage::Import, &binary_sig)
                            .unwrap();
                        module.declare_func_in_func($binary, bcx.func)
                    },
                    )*
                }
            }
        }
    };
}

impl_math_fns!(sin, cos, tan, asin, acos, atan, sinh, cosh, tanh, asinh, acosh, atanh, exp, ln, sqrt; powc; norm, arg);
