// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::{for_each_rust_file, repository_root};

#[test]
fn event_payload_fields_are_credential_free() {
    let root = repository_root();
    let desktop = root.join("backend/core/src/desktop");
    let mut payloads = Vec::new();
    for_each_rust_file(&desktop, &mut |_, source| {
        payloads.extend(payload_names(source));
    });
    let mut definitions = HashMap::new();
    collect_type_definitions(&desktop, &mut definitions);
    collect_type_definitions(&root.join("backend/workers/host/src"), &mut definitions);
    let fields = reachable_fields(&payloads, &definitions);
    assert_fields_credential_free("desktop event payloads", &fields);
}

fn assert_fields_credential_free(origin: &str, fields: &[String]) {
    const BANNED: [&str; 7] = [
        "token",
        "password",
        "secret",
        "credential",
        "api_key",
        "apikey",
        "session",
    ];
    for field in fields {
        let lower = field.to_ascii_lowercase();
        assert!(
            !BANNED.iter().any(|banned| lower.contains(banned)),
            "{origin} field {field} exposes a credential"
        );
    }
}

fn payload_names(source: &str) -> Vec<String> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    file.items.iter().filter_map(payload_name).collect()
}

fn payload_name(item: &syn::Item) -> Option<String> {
    let syn::Item::Impl(item) = item else {
        return None;
    };
    let (path, _) = item.trait_.as_ref()?;
    if !path.is_ident("EventPayload") {
        return None;
    }
    let syn::Type::Path(target) = &*item.self_ty else {
        return None;
    };
    Some(target.path.segments.last()?.ident.to_string())
}

fn collect_type_definitions(root: &Path, definitions: &mut HashMap<String, TypeInfo>) {
    for_each_rust_file(root, &mut |_, source| {
        let Ok(file) = syn::parse_file(source) else {
            return;
        };
        collect_definitions(&file, definitions);
    });
}

fn collect_definitions(file: &syn::File, definitions: &mut HashMap<String, TypeInfo>) {
    for item in &file.items {
        if let Some((name, info)) = definition(item) {
            definitions.insert(name, info);
        }
    }
}

fn definition(item: &syn::Item) -> Option<(String, TypeInfo)> {
    match item {
        syn::Item::Struct(item) => Some((item.ident.to_string(), type_info(&item.fields))),
        syn::Item::Enum(item) => Some((item.ident.to_string(), enum_info(&item.variants))),
        _ => None,
    }
}

#[derive(Default)]
struct TypeInfo {
    fields: Vec<String>,
    related: Vec<String>,
}

fn enum_info(variants: &syn::punctuated::Punctuated<syn::Variant, syn::Token![,]>) -> TypeInfo {
    let mut info = TypeInfo::default();
    for variant in variants {
        merge_type_info(&mut info, &type_info(&variant.fields));
    }
    info
}

fn type_info(fields: &syn::Fields) -> TypeInfo {
    let mut info = TypeInfo::default();
    match fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .for_each(|field| collect_field(field, &mut info)),
        syn::Fields::Unnamed(unnamed) => unnamed
            .unnamed
            .iter()
            .for_each(|field| collect_type_names(&field.ty, &mut info.related)),
        syn::Fields::Unit => {}
    }
    info
}

fn collect_field(field: &syn::Field, info: &mut TypeInfo) {
    if let Some(ident) = &field.ident {
        info.fields.push(ident.to_string());
    }
    collect_type_names(&field.ty, &mut info.related);
}

fn merge_type_info(target: &mut TypeInfo, source: &TypeInfo) {
    target.fields.extend(source.fields.iter().cloned());
    target.related.extend(source.related.iter().cloned());
}

fn collect_type_names(ty: &syn::Type, output: &mut Vec<String>) {
    match ty {
        syn::Type::Path(path) => collect_path_names(path, output),
        syn::Type::Reference(reference) => collect_type_names(&reference.elem, output),
        syn::Type::Paren(paren) => collect_type_names(&paren.elem, output),
        syn::Type::Group(group) => collect_type_names(&group.elem, output),
        syn::Type::Tuple(tuple) => tuple
            .elems
            .iter()
            .for_each(|ty| collect_type_names(ty, output)),
        syn::Type::Slice(slice) => collect_type_names(&slice.elem, output),
        syn::Type::Array(array) => collect_type_names(&array.elem, output),
        _ => {}
    }
}

fn collect_path_names(path: &syn::TypePath, output: &mut Vec<String>) {
    let Some(segment) = path.path.segments.last() else {
        return;
    };
    output.push(segment.ident.to_string());
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return;
    };
    arguments.args.iter().for_each(|argument| {
        if let syn::GenericArgument::Type(ty) = argument {
            collect_type_names(ty, output);
        }
    });
}

fn reachable_fields(payloads: &[String], definitions: &HashMap<String, TypeInfo>) -> Vec<String> {
    let mut pending: Vec<&str> = payloads.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    let mut fields = Vec::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.to_owned()) {
            continue;
        }
        let Some(info) = definitions.get(name) else {
            continue;
        };
        fields.extend(info.fields.iter().cloned());
        pending.extend(info.related.iter().map(String::as_str));
    }
    fields
}
