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

local function analyze_page(tree, overall_kind_counts)
  local nodes = tree.nodes or {}
  local page_kind_counts = {}
  local max_depth = 0

  for _, node in ipairs(nodes) do
    local depth = node.depth or 0
    if depth > max_depth then
      max_depth = depth
    end

    local kind = node.kind
    if type(kind) ~= "string" or kind == "" then
      kind = "UNKNOWN"
    end
    page_kind_counts[kind] = (page_kind_counts[kind] or 0) + 1
    overall_kind_counts[kind] = (overall_kind_counts[kind] or 0) + 1
  end

  return {
    page_index = tree.page_index or 0,
    page_name = tree.page_name or "",
    node_count = #nodes,
    max_depth = max_depth,
    kind_counts = page_kind_counts,
  }
end

local function run_summary(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local target_page = nil
  if params.page ~= nil then
    target_page = parse_non_negative_int(params.page, "page")
  end

  local info = op.info(file)
  local vars = op.variables(file)
  local overall_kind_counts = {}
  local page_summaries = {}
  local total_nodes = 0
  local overall_max_depth = 0

  if target_page ~= nil then
    local tree = op.tree(file, target_page, nil)
    local summary = analyze_page(tree, overall_kind_counts)
    total_nodes = summary.node_count
    overall_max_depth = summary.max_depth
    table.insert(page_summaries, summary)
  else
    local pages = info.pages or {}
    for _, page_meta in ipairs(pages) do
      local tree = op.tree(file, page_meta.index, nil)
      local summary = analyze_page(tree, overall_kind_counts)
      total_nodes = total_nodes + summary.node_count
      if summary.max_depth > overall_max_depth then
        overall_max_depth = summary.max_depth
      end
      table.insert(page_summaries, summary)
    end
  end

  local collections = vars.collections or {}
  local variables = vars.variables or {}
  local value_type_counts = {}
  for _, var in ipairs(variables) do
    local value_type = var.value_type
    if type(value_type) ~= "string" or value_type == "" then
      value_type = "UNKNOWN"
    end
    value_type_counts[value_type] = (value_type_counts[value_type] or 0) + 1
  end

  return {
    file = file,
    info = info,
    variables = {
      collection_count = #collections,
      variable_count = #variables,
      value_type_counts = value_type_counts,
      collections = collections,
    },
    pages = page_summaries,
    node_count = total_nodes,
    max_depth = overall_max_depth,
    kind_counts = overall_kind_counts,
  }
end

local function render_review_prompt(args)
  local file = args and args.file or "design.fig"
  local summary = run_summary({ file = file, page = args and args.page or nil })
  return string.format(
    "Analyze `%s`: %d node(s) across %d page(s), max depth %d, %d variable(s). Highlight hierarchy complexity and token coverage gaps.",
    file,
    summary.node_count or 0,
    #(summary.pages or {}),
    summary.max_depth or 0,
    summary.variables and summary.variables.variable_count or 0
  )
end

return {
  name = "analyze",
  version = "0.2.0",
  description = "Aggregate node counts, layer kind histograms, depth metrics, and variable stats",
  capabilities = { "doc:read" },
  hooks = {
    analyzers = { "structure", "kinds", "depth", "variables" },
    prompts = { "design_review" },
  },
  commands = {
    summary = {
      description = "Compute structural and variable summary metrics for a .fig document",
      run = run_summary,
    },
  },
  prompts = {
    design_review = {
      description = "Generate an architecture and token coverage prompt from .fig metrics",
      arguments = {
        { name = "file", description = "Path to the .fig document within workspace root", required = true },
        { name = "page", description = "Optional 0-based page index", required = false },
      },
      render = render_review_prompt,
    },
  },
  tools = {
    summary = {
      description = "Aggregate document info, variables, per-page and overall node counts, kind histogram, and max depth",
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
            description = "Optional 0-based page index; omits to summarize all pages",
          },
        },
      },
      run = run_summary,
    },
  },
}