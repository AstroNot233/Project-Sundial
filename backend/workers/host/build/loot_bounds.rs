use std::{
    fs, io,
    path::{Path, PathBuf},
};

const HEADER: &str = "loot_table_context.h";
const GENERATOR: &str = "loot_table_context.c";
const PARSER: &str = "loot_table_parser.c";

/// The pinned engine writes into fixed-size loot arrays. Patch its writers before compiling it.
pub(super) fn prepare(out: &Path, sources: &mut [String]) -> io::Result<PathBuf> {
    let header = patch_file(
        out,
        HEADER,
        include_str!("../../../../vendor/cubiomes/loot/loot_table_context.h"),
        &[(
            "    ItemStack generated_items[27];",
            "    ItemStack generated_items[27];\n    int generated_items_truncated;\n    int unresolved_subtables_truncated;",
        )],
    )?;
    let generator = patch_file(
        out,
        GENERATOR,
        include_str!("../../../../vendor/cubiomes/loot/loot_table_context.c"),
        &[
            (
                "    int pool_count = context->subtable_pool_count[subtable_index];",
                "    if (subtable_index >= context->subtable_count) return;\n    int pool_count = context->subtable_pool_count[subtable_index];",
            ),
            (
                "        // add the non-empty entry",
                "        if (context->generated_item_count >= sizeof(context->generated_items) / sizeof(context->generated_items[0])) {\n            context->generated_items_truncated = 1;\n            return;\n        }\n        // add the non-empty entry",
            ),
            (
                "    context->generated_item_count = 0;",
                "    context->generated_item_count = 0;\n    context->generated_items_truncated = 0;",
            ),
        ],
    )?;
    let parser = patch_file(
        out,
        PARSER,
        include_str!("../../../../vendor/cubiomes/loot/loot_table_parser.c"),
        &[
            (
                "        if (ltid == 0) {",
                "        if (ltid == 0 && ctx->unresolved_subtable_count >= sizeof(ctx->unresolved_subtable_names) / sizeof(ctx->unresolved_subtable_names[0])) {\n            ctx->unresolved_subtables_truncated = 1;\n            ltid = -1;\n        }\n        if (ltid == 0) {",
            ),
            (
                "    context->unresolved_subtable_count = 0;",
                "    context->unresolved_subtable_count = 0;\n    context->unresolved_subtables_truncated = 0;",
            ),
        ],
    )?;
    replace_source(sources, GENERATOR, &generator)?;
    replace_source(sources, PARSER, &parser)?;
    Ok(header)
}

fn patch_file(
    output: &Path,
    name: &str,
    source: &str,
    edits: &[(&str, &str)],
) -> io::Result<PathBuf> {
    let mut source = source.replace("\r\n", "\n");
    for &(original, replacement) in edits {
        if source.matches(original).count() != 1 {
            return Err(io::Error::other(format!(
                "Cubiomes loot bounds patch no longer matches {name}"
            )));
        }
        source = source.replacen(original, replacement, 1);
    }
    let path = output.join(name);
    fs::write(&path, source)?;
    Ok(path)
}

fn replace_source(sources: &mut [String], input: &str, output: &Path) -> io::Result<()> {
    let suffix = format!("/loot/{input}");
    let source = sources
        .iter_mut()
        .find(|source| source.ends_with(&suffix))
        .ok_or_else(|| io::Error::other("Cubiomes loot source is missing from the worker build"))?;
    *source = output.to_string_lossy().into_owned();
    Ok(())
}
