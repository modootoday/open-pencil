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

local function clamp01(value)
  local num = tonumber(value) or 0
  if num < 0 then
    return 0
  elseif num > 1 then
    return 1
  end
  return num
end

local function to_byte(channel)
  return math.floor(clamp01(channel) * 255 + 0.5)
end

local function color_to_hex(color)
  local r = to_byte(color.r)
  local g = to_byte(color.g)
  local b = to_byte(color.b)
  local a = to_byte(color.a ~= nil and color.a or 1)
  if a >= 255 then
    return string.format("#%02x%02x%02x", r, g, b)
  end
  return string.format("#%02x%02x%02x%02x", r, g, b, a)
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

local function collect_page_details(file, params)
  local target_page = nil
  if params.page ~= nil then
    target_page = parse_non_negative_int(params.page, "page")
  end
  local max_depth = nil
  if params.max_depth ~= nil then
    max_depth = parse_non_negative_int(params.max_depth, "max_depth")
  elseif params.depth ~= nil then
    max_depth = parse_non_negative_int(params.depth, "depth")
  end

  local pages_data = {}
  if target_page ~= nil then
    local details = unwrap_details(openpencil.page_details(file, target_page, max_depth))
    table.insert(pages_data, {
      page_index = target_page,
      nodes = details,
    })
  else
    local info = openpencil.info(file)
    local pages = info.pages or {}
    for _, page_meta in ipairs(pages) do
      local idx = page_meta.index or 0
      local details = unwrap_details(openpencil.page_details(file, idx, max_depth))
      table.insert(pages_data, {
        page_index = idx,
        page_name = page_meta.name or "",
        nodes = details,
      })
    end
  end
  return pages_data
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

  local info = openpencil.info(file)
  local vars = openpencil.variables(file)
  local overall_kind_counts = {}
  local page_summaries = {}
  local total_nodes = 0
  local overall_max_depth = 0

  if target_page ~= nil then
    local tree = openpencil.tree(file, target_page, nil)
    local summary = analyze_page(tree, overall_kind_counts)
    total_nodes = summary.node_count
    overall_max_depth = summary.max_depth
    table.insert(page_summaries, summary)
  else
    local pages = info.pages or {}
    for _, page_meta in ipairs(pages) do
      local tree = openpencil.tree(file, page_meta.index, nil)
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

local function run_colors(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local include_hidden = params.include_hidden == true
  local mode = type(params.mode) == "string" and not is_blank(params.mode) and params.mode or nil
  local pages_data = collect_page_details(file, params)
  local resolved_vars = openpencil.resolved_variables(file, mode)

  local token_by_hex = {}
  local token_colors = {}
  for _, var in ipairs(resolved_vars.variables or {}) do
    local res = var.resolved
    if type(res) == "table" and res.type == "color" and type(res.value) == "table" then
      local hex = color_to_hex(res.value)
      if token_by_hex[hex] == nil then
        token_by_hex[hex] = {}
      end
      table.insert(token_by_hex[hex], var.name)
      table.insert(token_colors, {
        id = var.id,
        name = var.name,
        hex = hex,
      })
    end
  end

  local by_hex = {}
  local node_count = 0
  local total_usages = 0

  local function record_paints(node, paints, role)
    if type(paints) ~= "table" then
      return
    end
    for _, paint in ipairs(paints) do
      if type(paint) == "table" and (include_hidden or paint.visible ~= false) and type(paint.color) == "table" then
        local hex = color_to_hex(paint.color)
        local entry = by_hex[hex]
        if entry == nil then
          entry = {
            hex = hex,
            rgba = paint.color,
            fill_count = 0,
            stroke_count = 0,
            total_count = 0,
            tokens = token_by_hex[hex] or {},
            sample_nodes = {},
          }
          by_hex[hex] = entry
        end
        if role == "fill" then
          entry.fill_count = entry.fill_count + 1
        else
          entry.stroke_count = entry.stroke_count + 1
        end
        entry.total_count = entry.total_count + 1
        total_usages = total_usages + 1
        if #entry.sample_nodes < 5 then
          table.insert(entry.sample_nodes, node.id)
        end
      end
    end
  end

  for _, page_entry in ipairs(pages_data) do
    for _, node in ipairs(page_entry.nodes) do
      node_count = node_count + 1
      if include_hidden or node.visible ~= false then
        record_paints(node, node.fills, "fill")
        record_paints(node, node.strokes, "stroke")
      end
    end
  end

  local histogram = {}
  local tokenized_colors = 0
  local untokenized_colors = 0
  for _, entry in pairs(by_hex) do
    if #entry.tokens > 0 then
      tokenized_colors = tokenized_colors + 1
    else
      untokenized_colors = untokenized_colors + 1
    end
    table.insert(histogram, entry)
  end

  table.sort(histogram, function(a, b)
    if a.total_count ~= b.total_count then
      return a.total_count > b.total_count
    end
    return a.hex < b.hex
  end)

  return {
    file = file,
    pages_analyzed = #pages_data,
    node_count = node_count,
    total_color_usages = total_usages,
    unique_color_count = #histogram,
    tokenized_color_count = tokenized_colors,
    untokenized_color_count = untokenized_colors,
    token_color_count = #token_colors,
    colors = histogram,
    token_colors = token_colors,
  }
end

local function run_typography(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local pages_data = collect_page_details(file, params)
  local styles_map = {}
  local family_counts = {}
  local size_counts = {}
  local text_node_count = 0

  for _, page_entry in ipairs(pages_data) do
    for _, node in ipairs(page_entry.nodes) do
      if type(node.text) == "table" then
        text_node_count = text_node_count + 1
        local t = node.text
        local family = (type(t.font_family) == "string" and t.font_family ~= "") and t.font_family or "(unknown)"
        local style = (type(t.font_style) == "string" and t.font_style ~= "") and t.font_style or "Regular"
        local size = tonumber(t.font_size)
        local line_height = tonumber(t.line_height)
        local letter_spacing = tonumber(t.letter_spacing)

        family_counts[family] = (family_counts[family] or 0) + 1
        if size ~= nil then
          local size_key = tostring(size)
          size_counts[size_key] = (size_counts[size_key] or 0) + 1
        end

        local sig = string.format(
          "%s|%s|%s|%s|%s",
          family,
          style,
          tostring(size or ""),
          tostring(line_height or ""),
          tostring(letter_spacing or "")
        )
        local entry = styles_map[sig]
        if entry == nil then
          entry = {
            font_family = family,
            font_style = style,
            font_size = size,
            line_height = line_height,
            letter_spacing = letter_spacing,
            count = 0,
            sample_nodes = {},
          }
          styles_map[sig] = entry
        end
        entry.count = entry.count + 1
        if #entry.sample_nodes < 5 then
          table.insert(entry.sample_nodes, node.id)
        end
      end
    end
  end

  local styles = {}
  for _, entry in pairs(styles_map) do
    table.insert(styles, entry)
  end
  table.sort(styles, function(a, b)
    if a.count ~= b.count then
      return a.count > b.count
    end
    if a.font_family ~= b.font_family then
      return a.font_family < b.font_family
    end
    return (a.font_size or 0) < (b.font_size or 0)
  end)

  return {
    file = file,
    pages_analyzed = #pages_data,
    text_node_count = text_node_count,
    unique_style_count = #styles,
    styles = styles,
    families = family_counts,
    font_sizes = size_counts,
  }
end

local function sort_numeric_histogram(counts)
  local list = {}
  for k, count in pairs(counts) do
    table.insert(list, {
      value = tonumber(k) or k,
      count = count,
    })
  end
  table.sort(list, function(a, b)
    if a.count ~= b.count then
      return a.count > b.count
    end
    return tostring(a.value) < tostring(b.value)
  end)
  return list
end

local function run_spacing(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local pages_data = collect_page_details(file, params)
  local auto_layout_count = 0
  local mode_counts = {}
  local gap_counts = {}
  local pad_counts = {}
  local pad_box_counts = {}

  for _, page_entry in ipairs(pages_data) do
    for _, node in ipairs(page_entry.nodes) do
      if type(node.layout) == "table" then
        auto_layout_count = auto_layout_count + 1
        local l = node.layout
        local mode = (type(l.mode) == "string" and l.mode ~= "") and l.mode or "NONE"
        mode_counts[mode] = (mode_counts[mode] or 0) + 1

        local gap = tonumber(l.item_spacing) or 0
        local gap_key = tostring(gap)
        gap_counts[gap_key] = (gap_counts[gap_key] or 0) + 1

        local pt = tonumber(l.padding_top) or 0
        local pr = tonumber(l.padding_right) or 0
        local pb = tonumber(l.padding_bottom) or 0
        local pl = tonumber(l.padding_left) or 0
        for _, pv in ipairs({ pt, pr, pb, pl }) do
          local pk = tostring(pv)
          pad_counts[pk] = (pad_counts[pk] or 0) + 1
        end
        local box_key = string.format("%s/%s/%s/%s", tostring(pt), tostring(pr), tostring(pb), tostring(pl))
        pad_box_counts[box_key] = (pad_box_counts[box_key] or 0) + 1
      end
    end
  end

  local padding_boxes = {}
  for box, count in pairs(pad_box_counts) do
    table.insert(padding_boxes, { pattern = box, count = count })
  end
  table.sort(padding_boxes, function(a, b)
    if a.count ~= b.count then
      return a.count > b.count
    end
    return a.pattern < b.pattern
  end)

  return {
    file = file,
    pages_analyzed = #pages_data,
    auto_layout_count = auto_layout_count,
    mode_counts = mode_counts,
    item_spacing_histogram = sort_numeric_histogram(gap_counts),
    padding_histogram = sort_numeric_histogram(pad_counts),
    padding_boxes = padding_boxes,
  }
end

local function primary_solid_hex(paints)
  if type(paints) ~= "table" then
    return ""
  end
  for _, paint in ipairs(paints) do
    if type(paint) == "table" and paint.visible ~= false and type(paint.color) == "table" then
      return color_to_hex(paint.color)
    end
  end
  return ""
end

local function run_clusters(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local min_size = 2
  if params.min_size ~= nil then
    min_size = parse_non_negative_int(params.min_size, "min_size")
    if min_size < 1 then
      min_size = 1
    end
  end

  local pages_data = collect_page_details(file, params)
  local buckets = {}
  local node_count = 0

  for _, page_entry in ipairs(pages_data) do
    for _, node in ipairs(page_entry.nodes) do
      node_count = node_count + 1
      local kind = tostring(node.kind or "UNKNOWN")
      if kind ~= "CANVAS" then
        local w = node.bounds and math.floor((tonumber(node.bounds.width) or 0) + 0.5) or 0
        local h = node.bounds and math.floor((tonumber(node.bounds.height) or 0) + 0.5) or 0
        local fill_hex = primary_solid_hex(node.fills)
        local layout_mode = type(node.layout) == "table" and tostring(node.layout.mode or "") or ""
        local font_size = type(node.text) == "table" and tostring(node.text.font_size or "") or ""
        local sig = string.format(
          "%s|%dx%d|c=%d|f=%s|l=%s|fs=%s",
          kind,
          w,
          h,
          node.child_count or 0,
          fill_hex,
          layout_mode,
          font_size
        )

        local bucket = buckets[sig]
        if bucket == nil then
          bucket = {
            signature = sig,
            kind = kind,
            width = w,
            height = h,
            child_count = node.child_count or 0,
            fill_hex = fill_hex ~= "" and fill_hex or nil,
            layout_mode = layout_mode ~= "" and layout_mode or nil,
            count = 0,
            nodes = {},
          }
          buckets[sig] = bucket
        end
        bucket.count = bucket.count + 1
        if #bucket.nodes < 10 then
          table.insert(bucket.nodes, {
            page_index = page_entry.page_index,
            id = node.id,
            name = node.name,
          })
        end
      end
    end
  end

  local clusters = {}
  for _, bucket in pairs(buckets) do
    if bucket.count >= min_size then
      table.insert(clusters, bucket)
    end
  end

  table.sort(clusters, function(a, b)
    if a.count ~= b.count then
      return a.count > b.count
    end
    return a.signature < b.signature
  end)

  return {
    file = file,
    pages_analyzed = #pages_data,
    node_count = node_count,
    min_size = min_size,
    cluster_count = #clusters,
    clusters = clusters,
  }
end

local function compute_dfs_intervals(nodes)
  local meta = {}
  local stack = {}
  for idx, node in ipairs(nodes) do
    local depth = node.depth or 0
    while #stack > 0 and stack[#stack].depth >= depth do
      local top = table.remove(stack)
      meta[top.idx].exit_idx = idx - 1
    end
    local parent_id = #stack > 0 and stack[#stack].id or nil
    meta[idx] = {
      enter_idx = idx,
      exit_idx = #nodes,
      parent_id = parent_id,
    }
    table.insert(stack, { idx = idx, depth = depth, id = node.id })
  end
  while #stack > 0 do
    local top = table.remove(stack)
    meta[top.idx].exit_idx = #nodes
  end
  return meta
end

local function run_overlaps(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local min_area = tonumber(params.min_area) or 1.0
  if min_area < 0 then
    min_area = 0
  end

  local pages_data = collect_page_details(file, params)
  local overlaps = {}

  for _, page_entry in ipairs(pages_data) do
    local nodes = page_entry.nodes
    local dfs_meta = compute_dfs_intervals(nodes)
    local boxes = {}

    for idx, node in ipairs(nodes) do
      local kind = string.upper(tostring(node.kind or ""))
      local b = node.bounds
      if kind ~= "CANVAS" and node.visible ~= false and (node.opacity == nil or node.opacity > 0) and type(b) == "table" then
        local w = tonumber(b.width) or 0
        local h = tonumber(b.height) or 0
        local x = tonumber(b.x)
        local y = tonumber(b.y)
        if x ~= nil and y ~= nil and w > 0 and h > 0 then
          table.insert(boxes, {
            idx = idx,
            id = node.id,
            name = node.name,
            x1 = x,
            y1 = y,
            x2 = x + w,
            y2 = y + h,
            enter_idx = dfs_meta[idx].enter_idx,
            exit_idx = dfs_meta[idx].exit_idx,
            parent_id = dfs_meta[idx].parent_id,
          })
        end
      end
    end

    table.sort(boxes, function(a, b)
      if a.x1 ~= b.x1 then
        return a.x1 < b.x1
      end
      return a.idx < b.idx
    end)

    for i = 1, #boxes do
      local a = boxes[i]
      for j = i + 1, #boxes do
        local b = boxes[j]
        if b.x1 >= a.x2 then
          break
        end
        local a_is_ancestor = b.enter_idx > a.enter_idx and b.enter_idx <= a.exit_idx
        local b_is_ancestor = a.enter_idx > b.enter_idx and a.enter_idx <= b.exit_idx
        if not a_is_ancestor and not b_is_ancestor then
          local ix1 = math.max(a.x1, b.x1)
          local iy1 = math.max(a.y1, b.y1)
          local ix2 = math.min(a.x2, b.x2)
          local iy2 = math.min(a.y2, b.y2)
          if ix2 > ix1 and iy2 > iy1 then
            local area = (ix2 - ix1) * (iy2 - iy1)
            if area >= min_area then
              table.insert(overlaps, {
                page_index = page_entry.page_index,
                a_id = a.id,
                a_name = a.name,
                b_id = b.id,
                b_name = b.name,
                same_parent = a.parent_id ~= nil and a.parent_id == b.parent_id,
                intersection = {
                  x = ix1,
                  y = iy1,
                  width = ix2 - ix1,
                  height = iy2 - iy1,
                  area = area,
                },
              })
              if #overlaps >= 500 then
                break
              end
            end
          end
        end
      end
      if #overlaps >= 500 then
        break
      end
    end
  end

  return {
    file = file,
    pages_analyzed = #pages_data,
    min_area = min_area,
    overlap_count = #overlaps,
    overlaps = overlaps,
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

local function file_page_schema()
  return {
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
        description = "Optional 0-based page index; omits to analyze all pages",
      },
      max_depth = {
        type = "integer",
        minimum = 0,
        description = "Optional maximum traversal depth",
      },
    },
  }
end

return {
  name = "analyze",
  version = "0.4.0",
  description = "Aggregate structure, color palettes, typography, spacing, pattern clusters, and overlaps",
  capabilities = { "doc:read" },
  hooks = {
    analyzers = {
      "structure",
      "kinds",
      "depth",
      "variables",
      "colors",
      "typography",
      "spacing",
      "clusters",
      "overlaps",
    },
    prompts = { "design_review" },
  },
  commands = {
    summary = {
      description = "Compute structural and variable summary metrics for a .fig document",
      run = run_summary,
    },
    colors = {
      description = "Compute fill/stroke color histogram and token coverage for a .fig document",
      run = run_colors,
    },
    typography = {
      description = "Aggregate font families, styles, sizes, and line heights across text layers",
      run = run_typography,
    },
    spacing = {
      description = "Aggregate auto-layout modes, item spacing, and padding histograms",
      run = run_spacing,
    },
    clusters = {
      description = "Group recurring structural and visual layer signatures into candidate components",
      run = run_clusters,
    },
    overlaps = {
      description = "Detect non-ancestor bounding box overlaps across visible layers",
      run = run_overlaps,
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
    colors = {
      description = "Analyze fill/stroke color frequencies and design token coverage",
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
            description = "Optional 0-based page index",
          },
          mode = {
            type = "string",
            description = "Optional variable mode ID or name",
          },
          include_hidden = {
            type = "boolean",
            description = "Include hidden nodes and paints (default false)",
          },
        },
      },
      run = run_colors,
    },
    typography = {
      description = "Analyze text layer font families, styles, sizes, and line-height usage",
      input_schema = file_page_schema(),
      run = run_typography,
    },
    spacing = {
      description = "Analyze auto-layout directions, item spacing, and padding histograms",
      input_schema = file_page_schema(),
      run = run_spacing,
    },
    clusters = {
      description = "Cluster structurally similar layers into repeated component candidates",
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
            description = "Optional 0-based page index",
          },
          min_size = {
            type = "integer",
            minimum = 1,
            default = 2,
            description = "Minimum cluster count to report (default 2)",
          },
        },
      },
      run = run_clusters,
    },
    overlaps = {
      description = "Find overlapping non-ancestor bounding boxes on one or all pages",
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
            description = "Optional 0-based page index",
          },
          min_area = {
            type = "number",
            minimum = 0,
            default = 1.0,
            description = "Minimum intersection area in square pixels (default 1.0)",
          },
        },
      },
      run = run_overlaps,
    },
  },
}