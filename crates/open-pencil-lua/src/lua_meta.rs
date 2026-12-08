/// Canonical LuaLS / LuaCATS stub header rendered into `meta/openpencil.d.lua`.
///
/// Includes full type annotations and capability/sandbox documentation for all
/// `openpencil.*`, `openpencil.doc.*`, and plugin manifest surfaces exposed by `open-pencil-lua`.
#[must_use]
pub fn generate_open_pencil_lua_meta() -> String {
    OPENPENCIL_LUA_META_TEMPLATE.to_owned()
}

/// Embedded LuaCATS declaration template kept in lockstep with `meta/openpencil.d.lua`.
const OPENPENCIL_LUA_META_TEMPLATE: &str = r#"---@meta

---@class FormatInfo
---@field id string
---@field extensions string[]
---@field readable boolean
---@field writable boolean
---@field notes string

---@class PageSummary
---@field index integer
---@field name string
---@field occurrence_count integer

---@class DocumentInfo
---@field path string
---@field page_count integer
---@field pages PageSummary[]
---@field collection_count integer
---@field variable_count integer

---@class NodeSummary
---@field id string
---@field name string
---@field kind string
---@field depth integer
---@field child_count integer

---@class PageTree
---@field page_index integer
---@field page_name string
---@field nodes NodeSummary[]

---@class LayerMatch
---@field page_index integer
---@field id string
---@field name string
---@field kind string

---@class VariableCollectionSummary
---@field id string
---@field name string
---@field mode_count integer

---@class VariableSummary
---@field id string
---@field name string
---@field collection_id string
---@field value_type string

---@class VariablesSummary
---@field collections VariableCollectionSummary[]
---@field variables VariableSummary[]

---@class RgbaColor
---@field r number
---@field g number
---@field b number
---@field a number

--- Axis-aligned bounding box of a node in document coordinates.
---@class NodeBounds
---@field x number
---@field y number
---@field width number
---@field height number

--- Summary of a fill or stroke paint layer.
---@class PaintSummary
---@field kind string
---@field visible boolean
---@field opacity number
---@field color? RgbaColor

--- Typography properties extracted from a text node.
---@class TextStyleSummary
---@field characters string
---@field font_family? string
---@field font_style? string
---@field font_size? number
---@field line_height? number
---@field letter_spacing? number

--- Auto-layout frame spacing and padding metadata.
---@class AutoLayoutSummary
---@field mode string
---@field item_spacing number
---@field padding_top number
---@field padding_right number
---@field padding_bottom number
---@field padding_left number

--- Detailed inspection record for a single scene node.
---@class NodeDetail
---@field id string
---@field name string
---@field kind string
---@field depth integer
---@field child_count integer
---@field visible boolean
---@field opacity number
---@field bounds? NodeBounds
---@field corner_radius? number
---@field fills PaintSummary[]
---@field strokes PaintSummary[]
---@field stroke_weight? number
---@field effect_count integer
---@field text? TextStyleSummary
---@field layout? AutoLayoutSummary
---@field bound_variables string[]

--- Tagged literal value produced by variable resolution.
---@class ResolvedLiteral
---@field type "color"|"number"|"string"|"boolean"|"unsupported"
---@field value RgbaColor|number|string|boolean

--- Mode descriptor inside a variable collection.
---@class VariableModeSummary
---@field id string
---@field name string

--- Collection metadata with available modes and default mode ID.
---@class ResolvedCollectionSummary
---@field id string
---@field name string
---@field default_mode_id string
---@field modes VariableModeSummary[]

--- Single variable entry with its resolved mode value and optional alias target.
---@class ResolvedVariableEntry
---@field id string
---@field name string
---@field collection_id string
---@field value_type string
---@field mode_id string
---@field resolved? ResolvedLiteral
---@field alias_target? string

--- Resolved variable report across collections for a requested mode.
---@class ResolvedVariablesReport
---@field mode? string
---@field collections ResolvedCollectionSummary[]
---@field variables ResolvedVariableEntry[]

--- Reusable component or component set summary.
---@class ComponentSummary
---@field id string
---@field name string
---@field page_index integer
---@field kind string
---@field variant_count integer

--- Variable binding attached to a specific node field.
---@class LayerBindingSummary
---@field page_index integer
---@field node_id string
---@field node_name string
---@field field string
---@field variable_id string
---@field variable_name? string
---@field resolved? ResolvedLiteral

--- Font family/style usage count summary across the document.
---@class FontSummary
---@field family string
---@field style string
---@field usage_count integer

--- Design specification or annotation summary extracted from a page.
---@class SpecSummary
---@field page_index integer
---@field node_id string
---@field name string
---@field kind string
---@field status? string
---@field text_preview? string

--- Single property change recorded between two document snapshots.
---@class NodePropertyDiff
---@field node_id string
---@field node_name string
---@field field string
---@field before any
---@field after any

--- Structural and property-level node diff report for a page.
---@class NodeDiffReport
---@field before string
---@field after string
---@field page_index integer
---@field added NodeSummary[]
---@field removed NodeSummary[]
---@field changed NodePropertyDiff[]

--- Comprehensive context report for a node including detail, ancestors, and children.
---@class NodeDescribe
---@field page_index integer
---@field node NodeDetail
---@field ancestors NodeSummary[]
---@field children NodeSummary[]

--- Summary of a single layer inside a `.sketch` page.
---@class SketchLayerSummary
---@field id string
---@field name string
---@field kind string
---@field depth integer
---@field bounds? NodeBounds
---@field is_symbol_master boolean

--- Summary of a page parsed from a `.sketch` ZIP archive.
---@class SketchPageSummary
---@field id string
---@field name string
---@field layer_count integer
---@field layers SketchLayerSummary[]

--- Summary of a shared text style inside a `.sketch` document.
---@class SketchTextStyleSummary
---@field id string
---@field name string
---@field font_family? string
---@field font_size? number

--- Summary of a named color asset inside a `.sketch` document.
---@class SketchColorSummary
---@field name string
---@field color RgbaColor

--- High-level inspection report for a `.sketch` ZIP + JSON document.
---@class SketchDocumentSummary
---@field path string
---@field app_version? string
---@field page_count integer
---@field symbol_count integer
---@field pages SketchPageSummary[]
---@field text_styles SketchTextStyleSummary[]
---@field colors SketchColorSummary[]

---@class PatchOp
---@field op "rename_node"|"set_text"|"set_visible"|"set_opacity"|"set_solid_fill"|"set_variable_string"|"set_variable_float"|"set_variable_color"|"set_bounds"|"set_corner_radius"|"set_stroke"|"set_auto_layout"|"set_text_style"|"set_variable_boolean"
---@field node_id string
---@field name? string
---@field characters? string
---@field visible? boolean
---@field opacity? number
---@field color? RgbaColor
---@field value? string|number|boolean
---@field x? number
---@field y? number
---@field width? number
---@field height? number
---@field radius? number
---@field weight? number
---@field item_spacing? number
---@field padding_top? number
---@field padding_right? number
---@field padding_bottom? number
---@field padding_left? number
---@field font_size? number
---@field line_height? number
---@field letter_spacing? number

---@class PatchOptions
---@field output? string
---@field dry_run? boolean

---@class PatchRecordChange
---@field node_id string
---@field field string

---@class PatchReport
---@field input_path string
---@field output_path string
---@field dry_run boolean
---@field wrote boolean
---@field input_bytes integer
---@field output_bytes integer
---@field changed_count integer
---@field changes PatchRecordChange[]

---@class OpenPencilDocTarget
---@field path string

---@alias DocRef string|OpenPencilDocTarget

--- Read-only document bridge namespace exposed as `openpencil.doc`.
---@class OpenPencilDocBridge
local openpencil_doc = {}

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return DocumentInfo
function openpencil_doc.open(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return PageSummary[]
function openpencil_doc.pages(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return PageTree
function openpencil_doc.tree(target, page, max_depth) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary
function openpencil_doc.node(target, page, node_id) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param query string
---@param page? integer
---@return LayerMatch[]
function openpencil_doc.find(target, query, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param selector string
---@param page? integer
---@return LayerMatch[]
function openpencil_doc.query(target, selector, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return VariablesSummary
function openpencil_doc.variables(target) end

--- Inspect rich visual, layout, text, and variable-binding metadata for a single node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDetail
function openpencil_doc.node_detail(target, page, node_id) end

--- Inspect rich node details across a page up to an optional maximum depth.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return NodeDetail[]
function openpencil_doc.page_details(target, page, max_depth) end

--- Resolve variable values for an optional mode name or ID.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param mode? string
---@return ResolvedVariablesReport
function openpencil_doc.resolved_variables(target, mode) end

--- List reusable components and component sets in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return ComponentSummary[]
function openpencil_doc.components(target) end

--- List layer-to-variable bindings on an optional 0-based page index.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@return LayerBindingSummary[]
function openpencil_doc.bindings(target, page) end

--- Summarize font families, styles, and usage counts across the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return FontSummary[]
function openpencil_doc.fonts(target) end

--- List design specs and annotation nodes in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SpecSummary[]
function openpencil_doc.specs(target) end

--- Diff node additions, removals, and property changes between two SafeRoot-validated documents.
--- Requires capability: `"doc:read"`
---@param before DocRef
---@param after DocRef
---@param page? integer
---@return NodeDiffReport
function openpencil_doc.diff_nodes(before, after, page) end

--- Read UTF-8 text from an allowlisted interchange design file inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return string
function openpencil_doc.read_text(target) end

--- List ancestor nodes from the root page down to the parent of a target node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary[]
function openpencil_doc.ancestors(target, page, node_id) end

--- Inspect comprehensive node context including detail, ancestors, and direct children.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDescribe
function openpencil_doc.describe(target, page, node_id) end

--- Inspect a `.sketch` ZIP + JSON document inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SketchDocumentSummary
function openpencil_doc.sketch_inspect(target) end

--- Requires capability: `"doc:patch"`
---@param target DocRef
---@param ops PatchOp[]
---@param opts? PatchOptions
---@return PatchReport
function openpencil_doc.patch(target, ops, opts) end

--- Read-only host bridge global exposed to sandboxed Lua plugins.
---@class OpenPencilBridge
---@field doc OpenPencilDocBridge
openpencil = {}

---@return FormatInfo[]
function openpencil.formats() end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return DocumentInfo
function openpencil.info(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return PageSummary[]
function openpencil.pages(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return PageTree
function openpencil.tree(target, page, max_depth) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary
function openpencil.node(target, page, node_id) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param query string
---@param page? integer
---@return LayerMatch[]
function openpencil.find(target, query, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param selector string
---@param page? integer
---@return LayerMatch[]
function openpencil.query(target, selector, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return VariablesSummary
function openpencil.variables(target) end

--- Inspect rich visual, layout, text, and variable-binding metadata for a single node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDetail
function openpencil.node_detail(target, page, node_id) end

--- Inspect rich node details across a page up to an optional maximum depth.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return NodeDetail[]
function openpencil.page_details(target, page, max_depth) end

--- Resolve variable values for an optional mode name or ID.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param mode? string
---@return ResolvedVariablesReport
function openpencil.resolved_variables(target, mode) end

--- List reusable components and component sets in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return ComponentSummary[]
function openpencil.components(target) end

--- List layer-to-variable bindings on an optional 0-based page index.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@return LayerBindingSummary[]
function openpencil.bindings(target, page) end

--- Summarize font families, styles, and usage counts across the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return FontSummary[]
function openpencil.fonts(target) end

--- List design specs and annotation nodes in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SpecSummary[]
function openpencil.specs(target) end

--- Diff node additions, removals, and property changes between two SafeRoot-validated documents.
--- Requires capability: `"doc:read"`
---@param before DocRef
---@param after DocRef
---@param page? integer
---@return NodeDiffReport
function openpencil.diff_nodes(before, after, page) end

--- Read UTF-8 text from an allowlisted interchange design file inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return string
function openpencil.read_text(target) end

--- List ancestor nodes from the root page down to the parent of a target node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary[]
function openpencil.ancestors(target, page, node_id) end

--- Inspect comprehensive node context including detail, ancestors, and direct children.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDescribe
function openpencil.describe(target, page, node_id) end

--- Inspect a `.sketch` ZIP + JSON document inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SketchDocumentSummary
function openpencil.sketch_inspect(target) end

---@class ZipBundleEntry
---@field path string
---@field content string
---@field base64? boolean

--- Build a deterministic in-memory ZIP archive and return it as a base64 string.
--- Entry paths must be safe relative paths (no `..`, absolute, drive, backslash, or empty segments);
--- limits: 256 entries, 4 MiB per entry, 16 MiB total uncompressed.
--- Set `base64 = true` on an entry when `content` is base64-encoded binary data.
--- Requires capability: `"doc:read"`
---@param entries ZipBundleEntry[]
---@return string
function openpencil.zip_bundle(entries) end

--- Requires capability: `"doc:patch"`
---@param target DocRef
---@param ops PatchOp[]
---@param opts? PatchOptions
---@return PatchReport
function openpencil.patch(target, ops, opts) end

---@type any
INPUT = nil

---@class PluginPromptArg
---@field name string
---@field description string
---@field required? boolean

---@class PluginPromptMessage
---@field role "user"|"assistant"
---@field content string

---@class PluginPromptSpec
---@field description string
---@field arguments? PluginPromptArg[]
---@field render fun(args: table<string, any>): string|PluginPromptMessage[]

---@class PluginHooksSpec
---@field lint_rules? string[]
---@field analyzers? string[]
---@field exporters? string[]
---@field transforms? string[]
---@field prompts? string[]

---@class PluginCommandSpec
---@field description string
---@field run fun(input: table<string, any>): any

---@class PluginToolSpec
---@field description string
---@field input_schema table<string, any>
---@field run fun(args: table<string, any>): any

---@class PluginManifest
---@field name string
---@field version string
---@field description string
---@field capabilities? ("doc:read"|"doc:patch")[]
---@field hooks? PluginHooksSpec
---@field commands? table<string, PluginCommandSpec>
---@field tools? table<string, PluginToolSpec>
---@field prompts? table<string, PluginPromptSpec>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_openpencil_d_lua_matches_rust_host_generator() {
        let on_disk = include_str!("../../../meta/openpencil.d.lua").replace("\r\n", "\n");
        let generated = generate_open_pencil_lua_meta().replace("\r\n", "\n");
        assert_eq!(
            on_disk, generated,
            "meta/openpencil.d.lua drifted from open-pencil-lua"
        );
    }
}
