/// Canonical LuaLS / LuaCATS stub header rendered into `meta/op.d.lua`.
#[must_use]
pub fn generate_op_lua_meta() -> String {
    OP_LUA_META_TEMPLATE.to_owned()
}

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

--- Requires capability: `"doc:patch"`
---@param target DocRef
---@param ops PatchOp[]
---@param opts? PatchOptions
---@return PatchReport
function op_doc.patch(target, ops, opts) end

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
