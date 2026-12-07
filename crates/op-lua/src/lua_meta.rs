/// Canonical LuaLS / LuaCATS stub header rendered into `meta/op.d.lua`.
///
/// Includes full type annotations and capability/sandbox documentation for all
/// `op.*`, `op.doc.*`, and plugin manifest surfaces exposed by `op-lua`.
#[must_use]
pub fn generate_op_lua_meta() -> String {
    OP_LUA_META_TEMPLATE.to_owned()
}

/// Embedded LuaCATS declaration template kept in lockstep with `meta/op.d.lua`.
const OP_LUA_META_TEMPLATE: &str = r#"---@meta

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

---@class PatchOp
---@field op "rename_node"|"set_text"|"set_visible"|"set_opacity"|"set_solid_fill"|"set_variable_string"|"set_variable_float"|"set_variable_color"
---@field node_id string
---@field name? string
---@field characters? string
---@field visible? boolean
---@field opacity? number
---@field color? RgbaColor
---@field value? string|number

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

---@class OpDocTarget
---@field path string

---@alias DocRef string|OpDocTarget

--- Read-only document bridge namespace exposed as `op.doc`.
---@class OpDocBridge
local op_doc = {}

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return DocumentInfo
function op_doc.open(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return PageSummary[]
function op_doc.pages(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return PageTree
function op_doc.tree(target, page, max_depth) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary
function op_doc.node(target, page, node_id) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param query string
---@param page? integer
---@return LayerMatch[]
function op_doc.find(target, query, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param selector string
---@param page? integer
---@return LayerMatch[]
function op_doc.query(target, selector, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return VariablesSummary
function op_doc.variables(target) end

--- Inspect rich visual, layout, text, and variable-binding metadata for a single node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDetail
function op_doc.node_detail(target, page, node_id) end

--- Inspect rich node details across a page up to an optional maximum depth.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return NodeDetail[]
function op_doc.page_details(target, page, max_depth) end

--- Resolve variable values for an optional mode name or ID.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param mode? string
---@return ResolvedVariablesReport
function op_doc.resolved_variables(target, mode) end

--- List reusable components and component sets in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return ComponentSummary[]
function op_doc.components(target) end

--- List layer-to-variable bindings on an optional 0-based page index.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@return LayerBindingSummary[]
function op_doc.bindings(target, page) end

--- Summarize font families, styles, and usage counts across the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return FontSummary[]
function op_doc.fonts(target) end

--- List design specs and annotation nodes in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SpecSummary[]
function op_doc.specs(target) end

--- Diff node additions, removals, and property changes between two SafeRoot-validated documents.
--- Requires capability: `"doc:read"`
---@param before DocRef
---@param after DocRef
---@param page? integer
---@return NodeDiffReport
function op_doc.diff_nodes(before, after, page) end

--- Read UTF-8 text from an allowlisted interchange design file inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return string
function op_doc.read_text(target) end

--- Requires capability: `"doc:patch"`
---@param target DocRef
---@param ops PatchOp[]
---@param opts? PatchOptions
---@return PatchReport
function op_doc.patch(target, ops, opts) end

--- Read-only host bridge global exposed to sandboxed Lua plugins.
---@class OpBridge
---@field doc OpDocBridge
op = {}

---@return FormatInfo[]
function op.formats() end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return DocumentInfo
function op.info(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return PageSummary[]
function op.pages(target) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return PageTree
function op.tree(target, page, max_depth) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeSummary
function op.node(target, page, node_id) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param query string
---@param page? integer
---@return LayerMatch[]
function op.find(target, query, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@param selector string
---@param page? integer
---@return LayerMatch[]
function op.query(target, selector, page) end

--- Requires capability: `"doc:read"`
---@param target DocRef
---@return VariablesSummary
function op.variables(target) end

--- Inspect rich visual, layout, text, and variable-binding metadata for a single node.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param node_id string
---@return NodeDetail
function op.node_detail(target, page, node_id) end

--- Inspect rich node details across a page up to an optional maximum depth.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@param max_depth? integer
---@return NodeDetail[]
function op.page_details(target, page, max_depth) end

--- Resolve variable values for an optional mode name or ID.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param mode? string
---@return ResolvedVariablesReport
function op.resolved_variables(target, mode) end

--- List reusable components and component sets in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return ComponentSummary[]
function op.components(target) end

--- List layer-to-variable bindings on an optional 0-based page index.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@param page? integer
---@return LayerBindingSummary[]
function op.bindings(target, page) end

--- Summarize font families, styles, and usage counts across the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return FontSummary[]
function op.fonts(target) end

--- List design specs and annotation nodes in the document.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return SpecSummary[]
function op.specs(target) end

--- Diff node additions, removals, and property changes between two SafeRoot-validated documents.
--- Requires capability: `"doc:read"`
---@param before DocRef
---@param after DocRef
---@param page? integer
---@return NodeDiffReport
function op.diff_nodes(before, after, page) end

--- Read UTF-8 text from an allowlisted interchange design file inside SafeRoot.
--- Requires capability: `"doc:read"`
---@param target DocRef
---@return string
function op.read_text(target) end

--- Requires capability: `"doc:patch"`
---@param target DocRef
---@param ops PatchOp[]
---@param opts? PatchOptions
---@return PatchReport
function op.patch(target, ops, opts) end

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
    fn meta_op_d_lua_matches_rust_host_generator() {
        let on_disk = include_str!("../../../meta/op.d.lua").replace("\r\n", "\n");
        let generated = generate_op_lua_meta().replace("\r\n", "\n");
        assert_eq!(on_disk, generated, "meta/op.d.lua drifted from op-lua");
    }
}
