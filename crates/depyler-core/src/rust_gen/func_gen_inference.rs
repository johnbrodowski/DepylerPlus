//! Advanced function codegen: `impl RustCodeGen for HirFunction` and helpers.
//!
//! DEPYLER-COVERAGE-95: Extracted from func_gen.rs to reduce file size
//! and improve testability.

use crate::hir::*;
use crate::lifetime_analysis::LifetimeInference;
use crate::rust_gen::context::{CodeGenContext, ErrorType, RustCodeGen};
use crate::rust_gen::func_gen::{
    codegen_function_body, codegen_function_params, infer_return_type_from_body_with_params,
    propagate_return_type_to_vars,
};
use crate::rust_gen::func_gen_helpers::{
    codegen_function_attrs, codegen_generic_params, codegen_where_clause,
};
use crate::rust_gen::generator_gen::codegen_generator_function;
use crate::rust_gen::keywords::is_rust_keyword;
use crate::rust_gen::type_tokens::hir_type_to_tokens;
use anyhow::Result;
use quote::quote;

/// Detect if a function body contains nested function definitions that
/// return values, enabling the outer function to capture their types.
pub(crate) fn detect_returns_nested_function(
    func: &HirFunction,
    ctx: &mut CodeGenContext,
) -> Option<(String, Vec<HirParam>, Type)> {
    let mut nested_functions: std::collections::HashMap<String, (Vec<HirParam>, Type)> =
        std::collections::HashMap::new();

    for stmt in &func.body {
        if let HirStmt::FunctionDef { name, params, ret_type, body, .. } = stmt {
            let mut inferred_params = params.to_vec();
            for param in &mut inferred_params {
                if matches!(param.ty, Type::Unknown) {
                    if let Some(inferred_ty) =
                        crate::param_type_inference::infer_param_type_from_body(&param.name, body)
                    {
                        param.ty = inferred_ty;
                    }
                }
            }
            ctx.nested_function_params.insert(name.clone(), inferred_params.clone());
            nested_functions.insert(name.clone(), (inferred_params, ret_type.clone()));
        }
    }

    // Check if last statement returns a nested function name
    if let Some(HirStmt::Return(Some(HirExpr::Var(name)))) = func.body.last() {
        if let Some((params, ret_type)) = nested_functions.get(name) {
            return Some((name.clone(), params.clone(), ret_type.clone()));
        }
    }

    None
}

/// Pre-load HIR type annotations from assignment statements into ctx.var_types.
fn preload_hir_type_annotations(body: &[HirStmt], ctx: &mut CodeGenContext) {
    for stmt in body {
        preload_stmt_type_annotations(stmt, ctx);
    }
}

fn preload_stmt_type_annotations(stmt: &HirStmt, ctx: &mut CodeGenContext) {
    match stmt {
        HirStmt::Assign { target, type_annotation: Some(ty), .. } => {
            if let AssignTarget::Symbol(name) = target {
                if !matches!(ty, Type::Unknown) {
                    ctx.var_types.insert(name.clone(), ty.clone());
                }
            }
        }
        HirStmt::If { then_body, else_body, .. } => {
            for s in then_body {
                preload_stmt_type_annotations(s, ctx);
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    preload_stmt_type_annotations(s, ctx);
                }
            }
        }
        HirStmt::For { body, .. } | HirStmt::While { body, .. } => {
            for s in body {
                preload_stmt_type_annotations(s, ctx);
            }
        }
        HirStmt::Try { body, handlers, finalbody, .. } => {
            for s in body {
                preload_stmt_type_annotations(s, ctx);
            }
            for handler in handlers {
                for s in &handler.body {
                    preload_stmt_type_annotations(s, ctx);
                }
            }
            if let Some(finally) = finalbody {
                for s in finally {
                    preload_stmt_type_annotations(s, ctx);
                }
            }
        }
        HirStmt::With { body, .. } => {
            for s in body {
                preload_stmt_type_annotations(s, ctx);
            }
        }
        HirStmt::Block(stmts) => {
            for s in stmts {
                preload_stmt_type_annotations(s, ctx);
            }
        }
        _ => {}
    }
}

/// A dict or tuple type that still has an unsolved part
fn has_open_part(ty: &Type) -> bool {
    let open = |t: &Type| matches!(t, Type::Unknown | Type::UnificationVar(_)) || has_open_part(t);
    match ty {
        Type::Dict(key, val) => open(key) || open(val),
        Type::Tuple(items) => items.iter().any(open),
        _ => false,
    }
}

/// Compute effective return type, inferring from body if needed.
fn compute_effective_return_type(func: &HirFunction, ctx: &mut CodeGenContext) -> Type {
    let mut effective_ret = func.ret_type.clone();

    if matches!(effective_ret, Type::Unknown | Type::None) || has_open_part(&effective_ret) {
        // Try to infer return type from body
        if let Some(inferred) = infer_return_type_from_body_with_params(func, ctx) {
            if !matches!(inferred, Type::Unknown) && !has_open_part(&inferred) {
                effective_ret = inferred;
            }
        }
    }

    // Store for use during body codegen
    ctx.current_return_type = Some(effective_ret.clone());
    effective_ret
}

/// Build return type tokens from HirType.
fn build_return_type_tokens(
    effective_ret: &Type,
    can_fail: bool,
    error_type: &Option<ErrorType>,
) -> proc_macro2::TokenStream {
    if matches!(effective_ret, Type::None | Type::Unknown) && !can_fail {
        return quote! {};
    }

    let base_tokens = hir_type_to_tokens(effective_ret);

    if can_fail {
        match error_type {
            Some(ErrorType::Concrete(ty_str)) => {
                if let Ok(err_ty) = syn::parse_str::<syn::Type>(ty_str) {
                    if matches!(effective_ret, Type::None | Type::Unknown) {
                        quote! { -> Result<(), #err_ty> }
                    } else {
                        quote! { -> Result<#base_tokens, #err_ty> }
                    }
                } else {
                    quote! { -> Result<#base_tokens> }
                }
            }
            Some(ErrorType::DynBox) => {
                if matches!(effective_ret, Type::None | Type::Unknown) {
                    quote! { -> Result<(), Box<dyn std::error::Error>> }
                } else {
                    quote! { -> Result<#base_tokens, Box<dyn std::error::Error>> }
                }
            }
            None => {
                quote! { -> Result<#base_tokens> }
            }
        }
    } else {
        quote! { -> #base_tokens }
    }
}

/// Determine error type from function properties.
fn determine_error_type(func: &HirFunction) -> Option<ErrorType> {
    if !func.properties.can_fail {
        return None;
    }
    if func.properties.error_types.len() > 1 {
        Some(ErrorType::DynBox)
    } else if let Some(et) = func.properties.error_types.first() {
        let rust_err = map_python_error_to_rust(et);
        Some(ErrorType::Concrete(rust_err))
    } else {
        Some(ErrorType::DynBox)
    }
}

fn map_python_error_to_rust(error_type_str: &str) -> String {
    match error_type_str {
        "ValueError" => "ValueError".to_string(),
        "TypeError" => "TypeError".to_string(),
        "KeyError" => "KeyError".to_string(),
        "IndexError" => "IndexError".to_string(),
        "IOError" | "OSError" => "std::io::Error".to_string(),
        "FileNotFoundError" => "std::io::Error".to_string(),
        "ZeroDivisionError" => "ZeroDivisionError".to_string(),
        other => other.to_string(),
    }
}

/// Which of the written inputs are references
fn reference_flags(params: &[proc_macro2::TokenStream]) -> Vec<bool> {
    params
        .iter()
        .map(|p| {
            matches!(syn::parse2::<syn::FnArg>(p.clone()), Ok(syn::FnArg::Typed(t))
                if matches!(t.ty.as_ref(), syn::Type::Reference(_)))
        })
        .collect()
}

/// Record each function's defaults and reference inputs before any call to it is written
pub(crate) fn record_signatures(
    functions: &[HirFunction],
    ctx: &mut CodeGenContext,
) -> Result<()> {
    for func in functions {
        let defaults = func.params.iter().map(|p| p.default.clone()).collect();
        ctx.function_param_defaults.insert(func.name.clone(), defaults);
        // Command handlers have their inputs rewritten while they are written
        if func.name.starts_with("cmd_") || func.name.starts_with("handle_") {
            continue;
        }
        ctx.var_types.clear();
        ctx.slice_params.clear();
        let mut lifetimes = LifetimeInference::new();
        let lifetime_result = lifetimes
            .apply_elision_rules(func, ctx.type_mapper)
            .unwrap_or_else(|| lifetimes.analyze_function(func, ctx.type_mapper));
        crate::rust_gen::analyze_mutable_vars(&func.body, ctx, &func.params);
        let params = codegen_function_params(func, &lifetime_result, ctx)?;
        ctx.emitted_ref_params.insert(func.name.clone(), reference_flags(&params));
    }
    ctx.var_types.clear();
    ctx.slice_params.clear();
    ctx.mutable_vars.clear();
    Ok(())
}

impl RustCodeGen for HirFunction {
    fn to_rust_tokens(&self, ctx: &mut CodeGenContext) -> Result<proc_macro2::TokenStream> {
        ctx.var_types.clear();
        ctx.type_substitutions.clear();
        ctx.slice_params.clear();

        let name = if is_rust_keyword(&self.name) {
            syn::Ident::new_raw(&self.name, proc_macro2::Span::call_site())
        } else {
            syn::Ident::new(&self.name, proc_macro2::Span::call_site())
        };

        ctx.function_return_types.insert(self.name.clone(), self.ret_type.clone());

        let param_defaults: Vec<Option<HirExpr>> =
            self.params.iter().map(|p| p.default.clone()).collect();
        ctx.function_param_defaults.insert(self.name.clone(), param_defaults);

        // Generic type inference and substitutions
        let mut generic_registry = crate::generic_inference::TypeVarRegistry::new();
        let type_substitutions = generic_registry.infer_type_substitutions(self)?;
        if !type_substitutions.is_empty() {
            for param in &self.params {
                let substituted_ty = crate::generic_inference::TypeVarRegistry::apply_substitutions(
                    &param.ty,
                    &type_substitutions,
                );
                if substituted_ty != param.ty {
                    ctx.var_types.insert(param.name.clone(), substituted_ty);
                }
            }
            ctx.type_substitutions = type_substitutions;
        }

        let type_params = generic_registry.infer_function_generics(self)?;

        // Lifetime analysis
        let mut lifetime_inference = LifetimeInference::new();
        let lifetime_result = lifetime_inference
            .apply_elision_rules(self, ctx.type_mapper)
            .unwrap_or_else(|| lifetime_inference.analyze_function(self, ctx.type_mapper));

        let generic_params = codegen_generic_params(&type_params, &lifetime_result.lifetime_params);
        let where_clause = codegen_where_clause(&lifetime_result.lifetime_bounds);

        crate::rust_gen::analyze_mutable_vars(&self.body, ctx, &self.params);
        let params = codegen_function_params(self, &lifetime_result, ctx)?;
        ctx.emitted_ref_params.insert(self.name.clone(), reference_flags(&params));

        // Track parameter metadata
        for param in &self.params {
            if !matches!(param.ty, Type::Unknown) {
                ctx.var_types.insert(param.name.clone(), param.ty.clone());
            }
        }

        // Return type generation
        let effective_ret = compute_effective_return_type(self, ctx);
        let can_fail = self.properties.can_fail;
        let error_type = determine_error_type(self);
        // Python's `main() -> int` returns an exit code, which the body already turns into
        // `Ok(())` / `process::exit`; Rust's entry point cannot be declared to return `i32`
        let signature_ret = match effective_ret {
            Type::Int if self.name == "main" => Type::None,
            _ => effective_ret.clone(),
        };
        let return_type = build_return_type_tokens(&signature_ret, can_fail, &error_type);

        // Argparser setup
        if ctx.argparser_tracker.has_parsers() {
            if let Some(parser_info) = ctx.argparser_tracker.get_first_parser() {
                for arg in &parser_info.arguments {
                    if arg.rust_type().starts_with("Option<") {
                        ctx.precomputed_option_fields.insert(arg.rust_field_name().to_string());
                    }
                }
            }
        }
        crate::rust_gen::argparse_transform::preregister_subcommands_from_hir(
            self,
            &mut ctx.argparser_tracker,
        );

        // Generate body
        let was_main = ctx.is_main_function;
        ctx.is_main_function = self.name == "main";

        for param in &self.params {
            if !matches!(param.ty, Type::Unknown) {
                ctx.var_types.insert(param.name.clone(), param.ty.clone());
            }
        }
        preload_hir_type_annotations(&self.body, ctx);

        propagate_return_type_to_vars(&self.body, &mut ctx.var_types, &effective_ret);

        let mut body_stmts = codegen_function_body(self, can_fail, error_type, ctx)?;
        postprocess_argparser(ctx, &mut body_stmts);
        ctx.is_main_function = was_main;

        // Generate function attributes
        let attrs = codegen_function_attrs(
            &self.docstring,
            &self.properties,
            &self.annotations.custom_attributes,
        );

        // Dummy RustType for generator function (parameter is unused)
        let dummy_rust_ret = crate::type_mapper::RustType::Unit;

        let func_tokens = if self.properties.is_generator {
            codegen_generator_function(
                self,
                &name,
                &generic_params,
                &where_clause,
                &params,
                &attrs,
                &dummy_rust_ret,
                ctx,
            )?
        } else if self.properties.is_async {
            let nasa_mode = ctx.type_mapper.nasa_mode;
            if nasa_mode {
                quote! {
                    #(#attrs)*
                    pub fn #name #generic_params(#(#params),*) #return_type #where_clause {
                        #(#body_stmts)*
                    }
                }
            } else if self.name == "main" {
                ctx.needs_tokio = true;
                quote! {
                    #(#attrs)*
                    #[tokio::main]
                    pub async fn #name #generic_params(#(#params),*) #return_type #where_clause {
                        #(#body_stmts)*
                    }
                }
            } else {
                quote! {
                    #(#attrs)*
                    pub async fn #name #generic_params(#(#params),*) #return_type #where_clause {
                        #(#body_stmts)*
                    }
                }
            }
        } else {
            quote! {
                #(#attrs)*
                pub fn #name #generic_params(#(#params),*) #return_type #where_clause {
                    #(#body_stmts)*
                }
            }
        };

        Ok(func_tokens)
    }
}

/// Post-process body statements for argparser: generate Args struct, Commands enum,
/// inject precompute statements, and apply option field substitutions.
fn postprocess_argparser(
    ctx: &mut CodeGenContext,
    body_stmts: &mut Vec<proc_macro2::TokenStream>,
) {
    if !ctx.argparser_tracker.has_parsers() {
        return;
    }
    let Some(parser_info) = ctx.argparser_tracker.get_first_parser() else {
        return;
    };

    ctx.needs_clap = true;

    // Generate Commands enum if subcommands exist
    let commands_enum =
        crate::rust_gen::argparse_transform::generate_commands_enum(&ctx.argparser_tracker);
    if !commands_enum.is_empty() {
        ctx.generated_commands_enum = Some(commands_enum);
    }

    // Generate the Args struct definition
    let args_struct = crate::rust_gen::argparse_transform::generate_args_struct(
        parser_info,
        &ctx.argparser_tracker,
    );
    ctx.generated_args_struct = Some(args_struct);

    // Inject precompute statements for Option fields
    let precompute_stmts =
        crate::rust_gen::argparse_transform::generate_option_precompute(parser_info);
    if precompute_stmts.is_empty() {
        return;
    }

    // FIRST post-process body to replace args.<field>.is_some() with has_<field>
    let option_fields: Vec<String> = parser_info
        .arguments
        .iter()
        .filter(|arg| arg.rust_type().starts_with("Option<"))
        .map(|arg| arg.rust_field_name().to_string())
        .collect();

    if !option_fields.is_empty() {
        *body_stmts = body_stmts
            .iter()
            .map(|stmt| {
                let mut stmt_str = stmt.to_string();
                for field in &option_fields {
                    let pattern = format!("args . {} . is_some ()", field);
                    let replacement = format!("has_{}", field);
                    stmt_str = stmt_str.replace(&pattern, &replacement);
                    let pattern_none = format!("args . {} . is_none ()", field);
                    let replacement_none = format!("! has_{}", field);
                    stmt_str = stmt_str.replace(&pattern_none, &replacement_none);
                }
                syn::parse_str(&stmt_str).unwrap_or_else(|_| stmt.clone())
            })
            .collect();
    }

    // THEN inject precompute statements after replacement
    let insert_idx = body_stmts
        .iter()
        .position(|s| s.to_string().contains("Args :: parse"))
        .map(|i| i + 1)
        .unwrap_or(0);
    for (offset, stmt) in precompute_stmts.into_iter().enumerate() {
        body_stmts.insert(insert_idx + offset, stmt);
    }
}


#[cfg(test)]
mod main_signature_tests {
    use crate::DepylerPipeline;

    fn signature(code: &str) -> String {
        let out = DepylerPipeline::new().transpile(code).expect("transpile");
        let flat: String = out.chars().filter(|c| !c.is_whitespace()).collect();
        let start = flat.find("pubfnmain(").expect("main emitted");
        let end = start + flat[start..].find('{').expect("body");
        flat[start..end].to_string()
    }

    #[test]
    fn test_main_returning_int_is_not_declared_to_return_int() {
        let sig = signature("def main() -> int:\n    print('hi')\n    return 0\n");
        assert!(!sig.contains("i32"), "Rust main cannot return i32: {sig}");
    }

    #[test]
    fn test_fallible_main_returning_int_declares_unit_result() {
        let sig = signature(
            "def main() -> int:\n    with open('f') as f:\n        print(f.read())\n    return 0\n",
        );
        assert!(sig.contains("->Result<(),"), "expected Result<(), _>: {sig}");
    }

    fn flat(code: &str) -> String {
        let out = DepylerPipeline::new().transpile(code).expect("transpile");
        out.chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn test_main_returning_computed_int_keeps_exit_code() {
        let out = flat("def run() -> int:\n    return 3\n\ndef main() -> int:\n    return run()\n");
        assert!(out.contains("std::process::exit(run("), "{out}");
    }

    #[test]
    fn test_general_error_caller_converts_tail_call_error() {
        let out = flat(
            "def a() -> int:\n    raise ValueError('a')\n\ndef f(p: str) -> int:\n    text = open(p).read()\n    return a()\n",
        );
        assert!(out.contains("Ok(a()?)"), "{out}");
    }
}
