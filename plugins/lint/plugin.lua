local DEFAULT_MAX_DEPTH = 8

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

local function inspect_page(tree, max_depth, issues)
  local page_idx = tree.page_index or 0
  local page_name = tree.page_name or ""
  local nodes = tree.nodes or {}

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

  local siblings_by_depth = {}
  local max_seen_depth = -1

  for _, node in ipairs(nodes) do
    local depth = node.depth or 0
    local node_id = node.id or ""
    local node_name = node.name or ""

    for d = depth + 1, max_seen_depth do
      siblings_by_depth[d] = nil
    end
    max_seen_depth = depth

    if depth > max_depth then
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
    else
      local level = siblings_by_depth[depth]
      if level == nil then
        level = {}
        siblings_by_depth[depth] = level
      end
      if level[node_name] then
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
      else
        level[node_name] = true
      end
    end
  end
end

local function run_check(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local max_depth = DEFAULT_MAX_DEPTH
  if params.max_depth ~= nil then
    max_depth = parse_non_negative_int(params.max_depth, "max_depth")
  end

  local target_page = nil
  if params.page ~= nil then
    target_page = parse_non_negative_int(params.page, "page")
  end

  local info = op.info(file)
  local issues = {}
  local pages_checked = 0

  if target_page ~= nil then
    local tree = op.tree(file, target_page, nil)
    pages_checked = 1
    inspect_page(tree, max_depth, issues)
  else
    local pages = info.pages or {}
    for _, page_summary in ipairs(pages) do
      local tree = op.tree(file, page_summary.index, nil)
      pages_checked = pages_checked + 1
      inspect_page(tree, max_depth, issues)
    end
  end

  return {
    file = file,
    max_depth = max_depth,
    pages_checked = pages_checked,
    issue_count = #issues,
    issues = issues,
  }
end

local function render_audit_prompt(args)
  local file = args and args.file or "design.fig"
  local report = run_check({ file = file, max_depth = args and args.max_depth or DEFAULT_MAX_DEPTH })
  return string.format(
    "Review the %d structural lint issue(s) found in `%s` (%d page(s) checked). Propose safe `openpencil patch` renames for any unnamed or duplicate sibling layers.",
    report.issue_count or 0,
    file,
    report.pages_checked or 0
  )
end

return {
  name = "lint",
  version = "0.2.0",
  description = "Inspect .fig pages and layers for common structural lint issues",
  capabilities = { "doc:read" },
  hooks = {
    lint_rules = { "empty-page", "excessive-depth", "unnamed-layer", "duplicate-sibling-name" },
    prompts = { "audit_layers" },
  },
  commands = {
    check = {
      description = "Run design lint rules on one or all pages of a .fig document",
      run = run_check,
    },
  },
  prompts = {
    audit_layers = {
      description = "Run design lint checks and ask an agent to plan structural fixes",
      arguments = {
        { name = "file", description = "Path to the .fig document within workspace root", required = true },
        { name = "max_depth", description = "Maximum allowed layer depth", required = false },
      },
      render = render_audit_prompt,
    },
  },
  tools = {
    check = {
      description = "Inspect a .fig document for empty pages, excessive depth, unnamed layers, and duplicate sibling names",
      input_schema = {
        type = "object",
        required = { "file" },
        properties = {
          file = {
            type = "string",
            description = "Path to the .fig document within workspace root",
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
        },
      },
      run = run_check,
    },
  },
}