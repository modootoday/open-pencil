local DEFAULT_MAX_DEPTH = 8

local RULE_CATALOG = {
  {
    id = "empty-page",
    severity = "warning",
    description = "Page has no child layers",
    presets = { "minimal", "recommended", "strict" },
  },
  {
    id = "excessive-depth",
    severity = "warning",
    description = "Layer nesting depth exceeds max_depth",
    presets = { "recommended", "strict" },
  },
  {
    id = "unnamed-layer",
    severity = "warning",
    description = "Layer has an empty or whitespace-only name",
    presets = { "minimal", "recommended", "strict" },
  },
  {
    id = "duplicate-sibling-name",
    severity = "warning",
    description = "Sibling layers at the same depth share an identical name",
    presets = { "recommended", "strict" },
  },
  {
    id = "zero-opacity-visible",
    severity = "warning",
    description = "Layer is marked visible=true while opacity is <= 0",
    presets = { "recommended", "strict" },
  },
  {
    id = "non-integer-bounds",
    severity = "warning",
    description = "Layer x, y, width, or height has fractional sub-pixel coordinates",
    presets = { "recommended", "strict" },
  },
  {
    id = "unbound-solid-fill",
    severity = "warning",
    description = "Visible layer uses a solid fill without a bound color variable",
    presets = { "strict" },
  },
}

local PRESETS = {
  minimal = {
    ["empty-page"] = true,
    ["unnamed-layer"] = true,
  },
  recommended = {
    ["empty-page"] = true,
    ["excessive-depth"] = true,
    ["unnamed-layer"] = true,
    ["duplicate-sibling-name"] = true,
    ["zero-opacity-visible"] = true,
    ["non-integer-bounds"] = true,
  },
  strict = {
    ["empty-page"] = true,
    ["excessive-depth"] = true,
    ["unnamed-layer"] = true,
    ["duplicate-sibling-name"] = true,
    ["zero-opacity-visible"] = true,
    ["non-integer-bounds"] = true,
    ["unbound-solid-fill"] = true,
  },
}

local KNOWN_RULES = {}
for _, r in ipairs(RULE_CATALOG) do
  KNOWN_RULES[r.id] = r
end

local function is_blank(text)
  if type(text) ~= "string" then
    return true
  end
  return string.match(text, "^%s*$") ~= nil
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(string.format("%s must be a non-negative integer", field_name))
  end
  return num
end

local function is_non_integer(num)
  if type(num) ~= "number" then
    return false
  end
  if num ~= num or num == math.huge or num == -math.huge then
    return false
  end
  return math.abs(num - math.floor(num + 0.5)) > 1e-4
end

local function resolve_active_rules(params)
  if type(params.rule) == "string" and not is_blank(params.rule) then
    local selected = {}
    for part in string.gmatch(params.rule, "[^,%s]+") do
      if KNOWN_RULES[part] == nil then
        error(string.format("unknown lint rule: %s", part))
      end
      selected[part] = true
    end
    return selected, "custom"
  end

  local preset_name = "recommended"
  if type(params.preset) == "string" and not is_blank(params.preset) then
    preset_name = string.lower(params.preset)
  end
  local preset_set = PRESETS[preset_name]
  if preset_set == nil then
    error(string.format("unknown lint preset: %s (expected minimal, recommended, or strict)", preset_name))
  end
  return preset_set, preset_name
end

local function unwrap_details(res)
  if type(res) ~= "table" then
    return {}
  end
  if type(res.nodes) == "table" then
    return res.nodes
  end
  return res
end

local function index_fill_bindings(bindings_list)
  local bound_nodes = {}
  if type(bindings_list) ~= "table" then
    return bound_nodes
  end
  for _, entry in ipairs(bindings_list) do
    if type(entry) == "table" and type(entry.node_id) == "string" then
      local field = string.lower(tostring(entry.field or ""))
      if string.find(field, "fill", 1, true) ~= nil or field == "" then
        bound_nodes[entry.node_id] = true
      end
    end
  end
  return bound_nodes
end

local function has_visible_solid_fill(node)
  if type(node.fills) ~= "table" then
    return false
  end
  for _, paint in ipairs(node.fills) do
    if type(paint) == "table"
      and string.upper(tostring(paint.kind or "SOLID")) == "SOLID"
      and paint.visible ~= false
      and (paint.opacity == nil or paint.opacity > 0)
    then
      return true
    end
  end
  return false
end

local function inspect_page(page_idx, page_name, nodes, detail_by_id, fill_bound_nodes, active_rules, max_depth, issues, fix_ops)
  if active_rules["empty-page"] then
    if #nodes == 0 or (#nodes == 1 and (nodes[1].child_count or 0) == 0) then
      table.insert(issues, {
        rule = "empty-page",
        severity = "warning",
        page_index = page_idx,
        page_name = page_name,
        node_id = nodes[1] and nodes[1].id or nil,
        node_name = nodes[1] and nodes[1].name or page_name,
        message = "Page has no child layers",
      })
    end
  end

  local siblings_by_depth = {}
  local max_seen_depth = -1
  local duplicate_counts = {}

  for _, node in ipairs(nodes) do
    local depth = node.depth or 0
    local node_id = node.id or ""
    local node_name = node.name or ""
    local kind = string.upper(tostring(node.kind or "LAYER"))

    for d = depth + 1, max_seen_depth do
      siblings_by_depth[d] = nil
    end
    max_seen_depth = depth

    if active_rules["excessive-depth"] and depth > max_depth then
      table.insert(issues, {
        rule = "excessive-depth",
        severity = "warning",
        page_index = page_idx,
        page_name = page_name,
        node_id = node_id,
        node_name = node_name,
        depth = depth,
        max_depth = max_depth,
        message = string.format("Layer depth %d exceeds max_depth %d", depth, max_depth),
      })
    end

    if is_blank(node_name) then
      if active_rules["unnamed-layer"] then
        table.insert(issues, {
          rule = "unnamed-layer",
          severity = "warning",
          page_index = page_idx,
          page_name = page_name,
          node_id = node_id,
          node_name = node_name,
          depth = depth,
          message = "Layer has an empty or whitespace-only name",
        })
        if node_id ~= "" then
          table.insert(fix_ops, {
            op = "rename_node",
            node_id = node_id,
            name = string.format("%s-%s", kind, node_id),
          })
        end
      end
    else
      local level = siblings_by_depth[depth]
      if level == nil then
        level = {}
        siblings_by_depth[depth] = level
      end
      if level[node_name] then
        if active_rules["duplicate-sibling-name"] then
          duplicate_counts[node_name] = (duplicate_counts[node_name] or 1) + 1
          table.insert(issues, {
            rule = "duplicate-sibling-name",
            severity = "warning",
            page_index = page_idx,
            page_name = page_name,
            node_id = node_id,
            node_name = node_name,
            depth = depth,
            message = string.format("Duplicate sibling layer name %q at depth %d", node_name, depth),
          })
          if node_id ~= "" then
            table.insert(fix_ops, {
              op = "rename_node",
              node_id = node_id,
              name = string.format("%s (%d)", node_name, duplicate_counts[node_name]),
            })
          end
        end
      else
        level[node_name] = true
      end
    end

    local detail = detail_by_id[node_id]
    if detail ~= nil and kind ~= "CANVAS" then
      if active_rules["zero-opacity-visible"]
        and detail.visible == true
        and detail.opacity ~= nil
        and tonumber(detail.opacity) ~= nil
        and tonumber(detail.opacity) <= 0
      then
        table.insert(issues, {
          rule = "zero-opacity-visible",
          severity = "warning",
          page_index = page_idx,
          page_name = page_name,
          node_id = node_id,
          node_name = node_name,
          message = "Visible layer has zero opacity",
        })
        if node_id ~= "" then
          table.insert(fix_ops, {
            op = "set_visible",
            node_id = node_id,
            visible = false,
          })
        end
      end

      if active_rules["non-integer-bounds"] and type(detail.bounds) == "table" then
        local b = detail.bounds
        local bad = {}
        if is_non_integer(b.x) then table.insert(bad, "x") end
        if is_non_integer(b.y) then table.insert(bad, "y") end
        if is_non_integer(b.width) then table.insert(bad, "width") end
        if is_non_integer(b.height) then table.insert(bad, "height") end
        if #bad > 0 then
          table.insert(issues, {
            rule = "non-integer-bounds",
            severity = "warning",
            page_index = page_idx,
            page_name = page_name,
            node_id = node_id,
            node_name = node_name,
            message = string.format(
              "Layer bounds have non-integer %s (%.2f, %.2f, %.2fx%.2f)",
              table.concat(bad, "/"),
              tonumber(b.x) or 0,
              tonumber(b.y) or 0,
              tonumber(b.width) or 0,
              tonumber(b.height) or 0
            ),
          })
        end
      end

      if active_rules["unbound-solid-fill"]
        and detail.visible ~= false
        and has_visible_solid_fill(detail)
        and not fill_bound_nodes[node_id]
        and #(detail.bound_variables or {}) == 0
      then
        table.insert(issues, {
          rule = "unbound-solid-fill",
          severity = "warning",
          page_index = page_idx,
          page_name = page_name,
          node_id = node_id,
          node_name = node_name,
          message = "Visible solid fill is not bound to a color variable",
        })
      end
    end
  end
end

local function check_single_page(file, page_idx, active_rules, needs_details, needs_bindings, max_depth, issues, fix_ops)
  local tree = openpencil.tree(file, page_idx, nil)
  local page_name = tree.page_name or ""
  local nodes = tree.nodes or {}

  local detail_by_id = {}
  if needs_details then
    local details = unwrap_details(openpencil.page_details(file, page_idx, nil))
    for _, d in ipairs(details) do
      if type(d.id) == "string" then
        detail_by_id[d.id] = d
      end
    end
  end

  local fill_bound_nodes = {}
  if needs_bindings then
    fill_bound_nodes = index_fill_bindings(openpencil.bindings(file, page_idx))
  end

  inspect_page(
    tree.page_index or page_idx,
    page_name,
    nodes,
    detail_by_id,
    fill_bound_nodes,
    active_rules,
    max_depth,
    issues,
    fix_ops
  )
end

local function run_check(input)
  local params = input or {}
  local max_depth = DEFAULT_MAX_DEPTH
  if params.max_depth ~= nil then
    max_depth = parse_non_negative_int(params.max_depth, "max_depth")
  end

  if params.list_rules == true then
    return {
      file = type(params.file) == "string" and params.file or "",
      max_depth = max_depth,
      pages_checked = 0,
      issue_count = 0,
      issues = {},
      rules = RULE_CATALOG,
      presets = {
        minimal = { "empty-page", "unnamed-layer" },
        recommended = {
          "empty-page",
          "excessive-depth",
          "unnamed-layer",
          "duplicate-sibling-name",
          "zero-opacity-visible",
          "non-integer-bounds",
        },
        strict = {
          "empty-page",
          "excessive-depth",
          "unnamed-layer",
          "duplicate-sibling-name",
          "zero-opacity-visible",
          "non-integer-bounds",
          "unbound-solid-fill",
        },
      },
    }
  end

  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local active_rules, preset_name = resolve_active_rules(params)
  local needs_details = active_rules["zero-opacity-visible"] == true
    or active_rules["non-integer-bounds"] == true
    or active_rules["unbound-solid-fill"] == true
  local needs_bindings = active_rules["unbound-solid-fill"] == true

  local target_page = nil
  if params.page ~= nil then
    target_page = parse_non_negative_int(params.page, "page")
  end

  local info = openpencil.info(file)
  local issues = {}
  local fix_ops = {}
  local pages_checked = 0

  if target_page ~= nil then
    pages_checked = 1
    check_single_page(file, target_page, active_rules, needs_details, needs_bindings, max_depth, issues, fix_ops)
  else
    local pages = info.pages or {}
    for _, page_summary in ipairs(pages) do
      pages_checked = pages_checked + 1
      check_single_page(
        file,
        page_summary.index or 0,
        active_rules,
        needs_details,
        needs_bindings,
        max_depth,
        issues,
        fix_ops
      )
    end
  end

  return {
    file = file,
    preset = preset_name,
    max_depth = max_depth,
    pages_checked = pages_checked,
    issue_count = #issues,
    issues = issues,
    fix_ops = fix_ops,
  }
end

local function render_audit_prompt(args)
  local file = args and args.file or "design.fig"
  local report = run_check({
    file = file,
    max_depth = args and args.max_depth or DEFAULT_MAX_DEPTH,
    preset = args and args.preset or nil,
  })
  return string.format(
    "Review the %d structural lint issue(s) found in `%s` (%d page(s) checked). Propose safe `openpencil patch` fixes for any flagged layers.",
    report.issue_count or 0,
    file,
    report.pages_checked or 0
  )
end

return {
  name = "lint",
  version = "0.4.0",
  description = "Inspect .fig pages and layers for structural, opacity, bounds, and token-binding lint issues",
  capabilities = { "doc:read" },
  hooks = {
    lint_rules = {
      "empty-page",
      "excessive-depth",
      "unnamed-layer",
      "duplicate-sibling-name",
      "zero-opacity-visible",
      "unbound-solid-fill",
      "non-integer-bounds",
    },
    prompts = { "audit_layers" },
  },
  commands = {
    check = {
      description = "Run design lint rules on one or all pages of a .fig document, or list available rules",
      run = run_check,
    },
  },
  prompts = {
    audit_layers = {
      description = "Run design lint checks and ask an agent to plan structural fixes",
      arguments = {
        { name = "file", description = "Path to the .fig document within workspace root", required = true },
        { name = "max_depth", description = "Maximum allowed layer depth", required = false },
        { name = "preset", description = "Rule preset (minimal, recommended, strict)", required = false },
      },
      render = render_audit_prompt,
    },
  },
  tools = {
    check = {
      description = "Inspect a .fig document using minimal, recommended, or strict lint rules, or list rules",
      input_schema = {
        type = "object",
        properties = {
          file = {
            type = "string",
            description = "Path to the .fig document within workspace root (optional when list_rules is true)",
          },
          page = {
            type = "integer",
            minimum = 0,
            description = "Optional 0-based page index; omits to check all pages",
          },
          max_depth = {
            type = "integer",
            minimum = 0,
            description = "Maximum allowed layer depth (default 8)",
          },
          preset = {
            type = "string",
            enum = { "minimal", "recommended", "strict" },
            default = "recommended",
            description = "Rule preset (minimal, recommended, strict)",
          },
          rule = {
            type = "string",
            description = "Optional single rule ID (or comma-separated IDs) to run exclusively",
          },
          list_rules = {
            type = "boolean",
            description = "When true, return the catalog of supported rules and presets without inspecting a file",
          },
        },
      },
      run = run_check,
    },
  },
}