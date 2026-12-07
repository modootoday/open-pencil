local MAX_RENDER_DIM = 4096

local SUPPORTED_FORMATS = {
  markdown = true,
  spec = true,
  svg = true,
  jsx = true,
  ["tailwind-jsx"] = true,
  html = true,
  vue = true,
  react = true,
  ["component-map"] = true,
}

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(string.format("%s must be a non-negative integer", field_name))
  end
  return num
end

local function is_finite(num)
  return type(num) == "number" and num == num and num ~= math.huge and num ~= -math.huge
end

local function clamp01(value)
  local num = tonumber(value) or 0
  if not is_finite(num) or num < 0 then return 0 end
  if num > 1 then return 1 end
  return num
end

local function to_byte(channel)
  return math.floor(clamp01(channel) * 255 + 0.5)
end

local function color_to_hex6(color)
  return string.format("#%02x%02x%02x", to_byte(color.r), to_byte(color.g), to_byte(color.b))
end

local function color_to_hex(color)
  local r, g, b = to_byte(color.r), to_byte(color.g), to_byte(color.b)
  local a = to_byte(color.a ~= nil and color.a or 1)
  if a >= 255 then return string.format("#%02x%02x%02x", r, g, b) end
  return string.format("#%02x%02x%02x%02x", r, g, b, a)
end

local function strip_xml_ctrl(text)
  local s = string.gsub(tostring(text or ""), "[%z\1-\8\11\12\14-\31]", "")
  return s
end

local function escape_xml_attr(text)
  local s = strip_xml_ctrl(text)
  s = string.gsub(s, "&", "&amp;")
  s = string.gsub(s, '"', "&quot;")
  s = string.gsub(s, "'", "&apos;")
  s = string.gsub(s, "<", "&lt;")
  s = string.gsub(s, ">", "&gt;")
  return s
end

local function escape_html_text(text)
  local s = strip_xml_ctrl(text)
  s = string.gsub(s, "&", "&amp;")
  s = string.gsub(s, "<", "&lt;")
  s = string.gsub(s, ">", "&gt;")
  return s
end

local function escape_jsx_text(text)
  local s = escape_html_text(text)
  s = string.gsub(s, "{", "&#123;")
  s = string.gsub(s, "}", "&#125;")
  return s
end

local function fmt_num(num)
  local n = tonumber(num) or 0
  if not is_finite(n) then return "0" end
  if math.floor(n) == n and math.abs(n) < 1e12 then return string.format("%d", n) end
  local s = string.gsub(string.format("%.2f", n), "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
end

local function fmt_opacity(op_val)
  local s = string.gsub(string.format("%.3f", clamp01(op_val)), "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
end

local function to_pascal_case(kind)
  local parts = {}
  for word in string.gmatch(tostring(kind or ""), "[%a%d]+") do
    table.insert(parts, string.upper(string.sub(word, 1, 1)) .. string.lower(string.sub(word, 2)))
  end
  local name = table.concat(parts, "")
  if name == "" or not string.match(name, "^[A-Z]") then return "Layer" end
  return name
end

local function html_tag_for_kind(kind)
  local upper = string.upper(tostring(kind or ""))
  if upper == "CANVAS" or upper == "SECTION" then return "section" end
  if upper == "TEXT" then return "span" end
  return "div"
end

local function unwrap_details(res)
  if type(res) ~= "table" then return {} end
  if type(res.nodes) == "table" then return res.nodes end
  return res
end

local function index_details(details)
  local by_id = {}
  for _, d in ipairs(details) do
    if type(d) == "table" and type(d.id) == "string" then by_id[d.id] = d end
  end
  return by_id
end

local function first_visible_solid(paints)
  if type(paints) ~= "table" then return nil end
  for _, p in ipairs(paints) do
    if type(p) == "table" and p.visible ~= false and type(p.color) == "table" then
      local alpha = clamp01(p.opacity ~= nil and p.opacity or 1) * clamp01(p.color.a ~= nil and p.color.a or 1)
      if alpha > 0 then return p.color, alpha end
    end
  end
  return nil
end

local function render_markdown(info, tree)
  local page_index = tree.page_index or 0
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "") and tree.page_name or ("Page " .. tostring(page_index))
  local nodes = tree.nodes or {}
  local lines = { string.format("# %s (page %d of %d)", page_name, page_index, info.page_count or 0), "" }
  if #nodes == 0 then
    table.insert(lines, "_No layers on this page._")
    return table.concat(lines, "\n")
  end
  for _, node in ipairs(nodes) do
    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local name = (type(node.name) == "string" and node.name ~= "") and node.name or "(unnamed)"
    table.insert(lines, string.format("%s- [%s] **%s** (`%s`, children: %d)", string.rep("  ", node.depth or 0), kind, name, tostring(node.id or ""), node.child_count or 0))
  end
  return table.concat(lines, "\n")
end

local function render_spec(file, info, tree, details)
  local page_index = tree.page_index or 0
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "") and tree.page_name or ("Page " .. tostring(page_index))
  local components = openpencil.components(file) or {}
  local fonts = openpencil.fonts(file) or {}
  local specs = openpencil.specs(file) or {}
  local lines = {
    string.format("# Design Spec: %s", page_name), "",
    string.format("- **Source**: `%s`", file),
    string.format("- **Page**: %d of %d", page_index, info.page_count or 1),
    string.format("- **Nodes on Page**: %d", #details),
    string.format("- **Components**: %d", #components),
    string.format("- **Fonts**: %d", #fonts), "",
  }
  if #components > 0 then
    table.insert(lines, "## Components")
    for _, c in ipairs(components) do
      table.insert(lines, string.format("- **%s** (`%s`, kind: %s, variants: %d)", c.name or "", c.id or "", c.kind or "", c.variant_count or 0))
    end
    table.insert(lines, "")
  end
  if #fonts > 0 then
    table.insert(lines, "## Typography Inventory")
    for _, f in ipairs(fonts) do
      table.insert(lines, string.format("- %s / %s (%d usage(s))", f.family or "", f.style or "", f.usage_count or 0))
    end
    table.insert(lines, "")
  end
  if #specs > 0 then
    table.insert(lines, "## Annotations & Specs")
    for _, s in ipairs(specs) do
      table.insert(lines, string.format("- **%s** (`%s`, status: %s): %s", s.name or "", s.node_id or "", s.status or "none", s.text_preview or ""))
    end
    table.insert(lines, "")
  end
  table.insert(lines, "## Layer Specifications")
  for _, d in ipairs(details) do
    local parts = { string.format("[%s] **%s** (`%s`)", d.kind or "LAYER", d.name or "(unnamed)", d.id or "") }
    if type(d.bounds) == "table" then
      table.insert(parts, string.format("bounds=(%s, %s, %sx%s)", fmt_num(d.bounds.x), fmt_num(d.bounds.y), fmt_num(d.bounds.width), fmt_num(d.bounds.height)))
    end
    local fill_col = first_visible_solid(d.fills)
    if fill_col ~= nil then table.insert(parts, "fill=" .. color_to_hex(fill_col)) end
    local stroke_col = first_visible_solid(d.strokes)
    if stroke_col ~= nil then table.insert(parts, "stroke=" .. color_to_hex(stroke_col)) end
    if d.corner_radius ~= nil and d.corner_radius > 0 then table.insert(parts, "radius=" .. fmt_num(d.corner_radius)) end
    if type(d.layout) == "table" then
      table.insert(parts, string.format("layout=%s gap=%s pad=%s/%s/%s/%s", tostring(d.layout.mode or "NONE"), fmt_num(d.layout.item_spacing), fmt_num(d.layout.padding_top), fmt_num(d.layout.padding_right), fmt_num(d.layout.padding_bottom), fmt_num(d.layout.padding_left)))
    end
    if type(d.text) == "table" then
      table.insert(parts, string.format('font="%s %s" size=%s', tostring(d.text.font_family or ""), tostring(d.text.font_style or ""), fmt_num(d.text.font_size)))
    end
    table.insert(lines, string.format("%s- %s", string.rep("  ", d.depth or 0), table.concat(parts, " | ")))
  end
  return table.concat(lines, "\n")
end

local function build_inline_css_style(detail)
  if type(detail) ~= "table" then return nil end
  local props = {}
  if type(detail.bounds) == "table" then
    if is_finite(detail.bounds.width) and detail.bounds.width > 0 then table.insert(props, string.format("width: %spx", fmt_num(detail.bounds.width))) end
    if is_finite(detail.bounds.height) and detail.bounds.height > 0 then table.insert(props, string.format("height: %spx", fmt_num(detail.bounds.height))) end
  end
  if detail.opacity ~= nil and detail.opacity < 1 then table.insert(props, string.format("opacity: %s", fmt_opacity(detail.opacity))) end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then
    local key = string.upper(tostring(detail.kind or "")) == "TEXT" and "color" or "background-color"
    table.insert(props, string.format("%s: %s", key, color_to_hex(fill_col)))
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then table.insert(props, string.format("border-radius: %spx", fmt_num(detail.corner_radius))) end
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    table.insert(props, "display: flex")
    table.insert(props, detail.layout.mode == "HORIZONTAL" and "flex-direction: row" or "flex-direction: column")
    table.insert(props, string.format("gap: %spx", fmt_num(detail.layout.item_spacing)))
  end
  return #props > 0 and table.concat(props, "; ") or nil
end

local function tailwind_classes(detail)
  if type(detail) ~= "table" then return "" end
  local classes = {}
  local kind = string.upper(tostring(detail.kind or ""))
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    table.insert(classes, "flex")
    table.insert(classes, detail.layout.mode == "HORIZONTAL" and "flex-row" or "flex-col")
    if (detail.layout.item_spacing or 0) > 0 then table.insert(classes, string.format("gap-[%spx]", fmt_num(detail.layout.item_spacing))) end
    local pt, pr, pb, pl = tonumber(detail.layout.padding_top) or 0, tonumber(detail.layout.padding_right) or 0, tonumber(detail.layout.padding_bottom) or 0, tonumber(detail.layout.padding_left) or 0
    if pt == pr and pr == pb and pb == pl and pt > 0 then
      table.insert(classes, string.format("p-[%spx]", fmt_num(pt)))
    elseif pt > 0 or pr > 0 or pb > 0 or pl > 0 then
      table.insert(classes, string.format("pt-[%spx] pr-[%spx] pb-[%spx] pl-[%spx]", fmt_num(pt), fmt_num(pr), fmt_num(pb), fmt_num(pl)))
    end
  end
  if type(detail.bounds) == "table" then
    if (detail.bounds.width or 0) > 0 then table.insert(classes, string.format("w-[%spx]", fmt_num(detail.bounds.width))) end
    if (detail.bounds.height or 0) > 0 then table.insert(classes, string.format("h-[%spx]", fmt_num(detail.bounds.height))) end
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then table.insert(classes, string.format("rounded-[%spx]", fmt_num(detail.corner_radius))) end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then table.insert(classes, string.format("%s-[%s]", kind == "TEXT" and "text" or "bg", color_to_hex(fill_col))) end
  local stroke_col = first_visible_solid(detail.strokes)
  if stroke_col ~= nil then table.insert(classes, string.format("border border-[%s]", color_to_hex(stroke_col))) end
  if type(detail.text) == "table" and detail.text.font_size ~= nil then table.insert(classes, string.format("text-[%spx]", fmt_num(detail.text.font_size))) end
  return table.concat(classes, " ")
end

local function react_style_literal(detail)
  if type(detail) ~= "table" then return nil end
  local fields = {}
  if type(detail.bounds) == "table" then
    if (detail.bounds.width or 0) > 0 then table.insert(fields, string.format("width: %s", fmt_num(detail.bounds.width))) end
    if (detail.bounds.height or 0) > 0 then table.insert(fields, string.format("height: %s", fmt_num(detail.bounds.height))) end
  end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then
    local key = string.upper(tostring(detail.kind or "")) == "TEXT" and "color" or "backgroundColor"
    table.insert(fields, string.format('%s: "%s"', key, color_to_hex(fill_col)))
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then table.insert(fields, string.format("borderRadius: %s", fmt_num(detail.corner_radius))) end
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    table.insert(fields, 'display: "flex"')
    table.insert(fields, string.format('flexDirection: "%s"', detail.layout.mode == "HORIZONTAL" and "row" or "column"))
    table.insert(fields, string.format("gap: %s", fmt_num(detail.layout.item_spacing)))
  end
  return #fields > 0 and ("{ " .. table.concat(fields, ", ") .. " }") or nil
end

local function render_tag_tree(lines, nodes, base_indent, make_node_spec)
  local stack = {}
  for i, node in ipairs(nodes) do
    local depth = node.depth or 0
    while #stack > 0 and stack[#stack].depth >= depth do
      local top = table.remove(stack)
      table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
    end
    local tag, attrs, leaf_text, self_close = make_node_spec(node)
    local indent = string.rep("  ", base_indent + depth)
    local next_node = nodes[i + 1]
    local has_children = next_node ~= nil and (next_node.depth or 0) > depth
    if has_children then
      table.insert(lines, string.format("%s<%s %s>", indent, tag, attrs))
      table.insert(stack, { depth = depth, tag = tag })
    elseif self_close and leaf_text == "" then
      table.insert(lines, string.format("%s<%s %s />", indent, tag, attrs))
    else
      table.insert(lines, string.format("%s<%s %s>%s</%s>", indent, tag, attrs, leaf_text, tag))
    end
  end
  while #stack > 0 do
    local top = table.remove(stack)
    table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
  end
end

local function render_html(info, tree, detail_by_id)
  local lines = {
    string.format('<article data-openpencil-page="%d" data-page-count="%d" data-page-name="%s">', tree.page_index or 0, info.page_count or 0, escape_xml_attr(tree.page_name or "")),
  }
  render_tag_tree(lines, tree.nodes or {}, 1, function(node)
    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local detail = detail_by_id[node.id or ""]
    local attrs = string.format('data-id="%s" data-kind="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(kind), escape_xml_attr(node.name or ""))
    local style_str = build_inline_css_style(detail)
    if style_str ~= nil then attrs = attrs .. string.format(' style="%s"', escape_xml_attr(style_str)) end
    local text = (detail and detail.text and detail.text.characters) or node.name or ""
    return html_tag_for_kind(kind), attrs, escape_html_text(text), false
  end)
  table.insert(lines, "</article>")
  return table.concat(lines, "\n")
end

local function render_jsx(info, tree)
  local page_index = tree.page_index or 0
  local nodes = tree.nodes or {}
  local lines = {
    string.format("// OpenPencil JSX structural outline (page %d of %d)", page_index, info.page_count or 0),
    "export function PageOutline() {",
    "  return (",
  }
  if #nodes == 0 then
    table.insert(lines, string.format("    <Canvas pageIndex={%d} empty />", page_index))
  else
    render_tag_tree(lines, nodes, 2, function(node)
      local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "Layer"
      local attrs = string.format('id="%s" kind="%s" name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(kind), escape_xml_attr(node.name or ""))
      return to_pascal_case(kind), attrs, escape_jsx_text(node.name or ""), true
    end)
  end
  table.insert(lines, "  );")
  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function render_tailwind_jsx(info, tree, detail_by_id)
  local lines = {
    string.format("// OpenPencil Tailwind JSX export (page %d of %d)", tree.page_index or 0, info.page_count or 0),
    "export function PageDesign() {",
    "  return (",
  }
  render_tag_tree(lines, tree.nodes or {}, 2, function(node)
    local kind = string.upper(tostring(node.kind or ""))
    local tag = kind == "TEXT" and "span" or (kind == "CANVAS" and "section" or "div")
    local detail = detail_by_id[node.id or ""]
    local attrs = string.format('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local cls = tailwind_classes(detail)
    if cls ~= "" then attrs = attrs .. string.format(' className="%s"', escape_xml_attr(cls)) end
    local text = (detail and detail.text and detail.text.characters) or ""
    return tag, attrs, escape_jsx_text(text), true
  end)
  table.insert(lines, "  );")
  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function render_react(info, tree, detail_by_id)
  local lines = {
    'import React from "react";',
    string.format("// OpenPencil React component export (page %d of %d)", tree.page_index or 0, info.page_count or 0),
    "export function PageComponent(): React.ReactElement {",
    "  return (",
  }
  render_tag_tree(lines, tree.nodes or {}, 2, function(node)
    local kind = string.upper(tostring(node.kind or ""))
    local tag = kind == "TEXT" and "span" or (kind == "CANVAS" and "section" or "div")
    local detail = detail_by_id[node.id or ""]
    local attrs = string.format('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local style_obj = react_style_literal(detail)
    if style_obj ~= nil then attrs = attrs .. string.format(" style={%s}", style_obj) end
    local text = (detail and detail.text and detail.text.characters) or ""
    return tag, attrs, escape_jsx_text(text), true
  end)
  table.insert(lines, "  );")
  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function render_vue(info, tree, detail_by_id)
  local lines = { "<template>" }
  render_tag_tree(lines, tree.nodes or {}, 1, function(node)
    local detail = detail_by_id[node.id or ""]
    local attrs = string.format('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local style_str = build_inline_css_style(detail)
    if style_str ~= nil then attrs = attrs .. string.format(' style="%s"', escape_xml_attr(style_str)) end
    local text = (detail and detail.text and detail.text.characters) or node.name or ""
    return html_tag_for_kind(node.kind), attrs, escape_html_text(text), false
  end)
  table.insert(lines, "</template>")
  table.insert(lines, "")
  table.insert(lines, '<script setup lang="ts">')
  table.insert(lines, string.format("// OpenPencil Vue 3 export (page %d of %d)", tree.page_index or 0, info.page_count or 0))
  table.insert(lines, "</script>")
  return table.concat(lines, "\n")
end

local function render_component_map(file, tree, details)
  local page_index = tree.page_index or 0
  local components = openpencil.components(file) or {}
  local bindings = openpencil.bindings(file, page_index) or {}
  local instances = {}
  for _, d in ipairs(details) do
    local kind = string.upper(tostring(d.kind or ""))
    if kind == "INSTANCE" or kind == "COMPONENT" or kind == "SYMBOL" or kind == "STATE_GROUP" then
      table.insert(instances, { id = d.id, name = d.name, kind = d.kind, bounds = d.bounds, bound_variables = d.bound_variables })
    end
  end
  return {
    page_index = page_index,
    page_name = tree.page_name or "",
    component_count = #components,
    instance_count = #instances,
    binding_count = #bindings,
    components = components,
    instances = instances,
    bindings = bindings,
  }
end

local function render_wireframe_fallback_svg(tree)
  local nodes = tree.nodes or {}
  local width, margin, row_height = 640, 16, 28
  local height = math.min(MAX_RENDER_DIM, margin * 2 + math.max(1, #nodes) * row_height)
  local lines = {
    string.format('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d">', width, height, width, height),
    string.format('  <rect x="0" y="0" width="%d" height="%d" fill="#0f172a"/>', width, height),
  }
  for i, node in ipairs(nodes) do
    local x = margin + math.min(10, node.depth or 0) * 20
    local y = margin + (i - 1) * row_height
    if y + 22 > height then break end
    local bar_w = math.max(40, width - (x + margin))
    local kind = string.upper(tostring(node.kind or ""))
    local fill = "#334155"
    if kind == "CANVAS" then fill = "#1e293b"
    elseif kind == "FRAME" or kind == "SECTION" then fill = "#1d4ed8"
    elseif kind == "COMPONENT" or kind == "SYMBOL" or kind == "INSTANCE" then fill = "#7c3aed"
    elseif kind == "TEXT" then fill = "#0f766e" end
    table.insert(lines, string.format('  <rect x="%d" y="%d" width="%d" height="20" rx="4" fill="%s" stroke="#94a3b8" stroke-width="1"><title>%s</title></rect>', x, y, bar_w, fill, escape_html_text(node.name or node.id or "")))
  end
  table.insert(lines, "</svg>")
  return table.concat(lines, "\n")
end

local function render_svg(tree, details)
  local min_x, min_y, max_x, max_y = nil, nil, nil, nil
  local drawable = {}
  for _, d in ipairs(details) do
    local kind = string.upper(tostring(d.kind or ""))
    local node_op = d.opacity ~= nil and tonumber(d.opacity) or 1
    if kind ~= "CANVAS" and d.visible ~= false and is_finite(node_op) and node_op > 0 and type(d.bounds) == "table" then
      local b = d.bounds
      local x, y, w, h = tonumber(b.x), tonumber(b.y), tonumber(b.width), tonumber(b.height)
      if is_finite(x) and is_finite(y) and is_finite(w) and is_finite(h) and w > 0 and h > 0 then
        table.insert(drawable, { detail = d, kind = kind, x = x, y = y, w = w, h = h, node_opacity = clamp01(node_op) })
        if min_x == nil or x < min_x then min_x = x end
        if min_y == nil or y < min_y then min_y = y end
        if max_x == nil or (x + w) > max_x then max_x = x + w end
        if max_y == nil or (y + h) > max_y then max_y = y + h end
      end
    end
  end
  if #drawable == 0 then return render_wireframe_fallback_svg(tree) end

  local pad = 16
  local vb_x, vb_y = min_x - pad, min_y - pad
  local vb_w, vb_h = math.max(1, (max_x - min_x) + pad * 2), math.max(1, (max_y - min_y) + pad * 2)
  local svg_w, svg_h = math.min(MAX_RENDER_DIM, math.max(64, math.ceil(vb_w))), math.min(MAX_RENDER_DIM, math.max(64, math.ceil(vb_h)))
  local lines = {
    string.format('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="%s %s %s %s">', svg_w, svg_h, fmt_num(vb_x), fmt_num(vb_y), fmt_num(vb_w), fmt_num(vb_h)),
    string.format('  <rect x="%s" y="%s" width="%s" height="%s" fill="#f1f5f9"/>', fmt_num(vb_x), fmt_num(vb_y), fmt_num(vb_w), fmt_num(vb_h)),
  }

  for _, item in ipairs(drawable) do
    local d = item.detail
    local fill_col, fill_alpha = first_visible_solid(d.fills)
    local stroke_col, stroke_alpha = first_visible_solid(d.strokes)
    if item.kind == "TEXT" or type(d.text) == "table" then
      local t = d.text or {}
      local text_str = strip_xml_ctrl(t.characters or d.name or "")
      if text_str ~= "" then
        local font_size = tonumber(t.font_size) or 14
        if not is_finite(font_size) or font_size < 6 then font_size = 14 end
        local font_family = (type(t.font_family) == "string" and t.font_family ~= "") and t.font_family or "sans-serif"
        local text_fill = fill_col ~= nil and color_to_hex6(fill_col) or "#0f172a"
        local first_line = string.match(text_str, "^([^\r\n]*)") or text_str
        table.insert(lines, string.format('  <text x="%s" y="%s" font-family="%s, sans-serif" font-size="%s" fill="%s" fill-opacity="%s">%s</text>', fmt_num(item.x), fmt_num(item.y + font_size), escape_xml_attr(font_family), fmt_num(font_size), text_fill, fmt_opacity((fill_alpha or 1) * item.node_opacity), escape_html_text(first_line)))
      end
    else
      local fill_attr = fill_col ~= nil and string.format('fill="%s" fill-opacity="%s"', color_to_hex6(fill_col), fmt_opacity(fill_alpha * item.node_opacity)) or (stroke_col == nil and 'fill="none" stroke="#cbd5e1" stroke-width="1"' or 'fill="none"')
      local stroke_attr = ""
      if stroke_col ~= nil then
        local sw = tonumber(d.stroke_weight) or 1
        if not is_finite(sw) or sw < 0 then sw = 1 end
        stroke_attr = string.format(' stroke="%s" stroke-opacity="%s" stroke-width="%s"', color_to_hex6(stroke_col), fmt_opacity(stroke_alpha * item.node_opacity), fmt_num(sw))
      end
      if item.kind == "ELLIPSE" then
        table.insert(lines, string.format('  <ellipse cx="%s" cy="%s" rx="%s" ry="%s" %s%s/>', fmt_num(item.x + item.w / 2), fmt_num(item.y + item.h / 2), fmt_num(item.w / 2), fmt_num(item.h / 2), fill_attr, stroke_attr))
      else
        local rx_attr = (is_finite(d.corner_radius) and d.corner_radius > 0) and string.format(' rx="%s"', fmt_num(math.min(d.corner_radius, item.w / 2, item.h / 2))) or ""
        table.insert(lines, string.format('  <rect x="%s" y="%s" width="%s" height="%s"%s %s%s/>', fmt_num(item.x), fmt_num(item.y), fmt_num(item.w), fmt_num(item.h), rx_attr, fill_attr, stroke_attr))
      end
    end
  end
  table.insert(lines, "</svg>")
  return table.concat(lines, "\n")
end

local function run_outline(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then error("missing required parameter: file") end
  local page = params.page ~= nil and parse_non_negative_int(params.page, "page") or 0
  local format = params.format or "markdown"
  if not SUPPORTED_FORMATS[format] then
    error(string.format("unsupported export format: %s (expected markdown, spec, svg, jsx, tailwind-jsx, html, vue, react, or component-map)", tostring(format)))
  end

  local info = openpencil.info(file)
  local tree = openpencil.tree(file, page, nil)
  local output
  if format == "markdown" then
    output = render_markdown(info, tree)
  elseif format == "jsx" then
    output = render_jsx(info, tree)
  else
    local details = unwrap_details(openpencil.page_details(file, page, nil))
    local detail_by_id = index_details(details)
    if format == "spec" then output = render_spec(file, info, tree, details)
    elseif format == "svg" then output = render_svg(tree, details)
    elseif format == "html" then output = render_html(info, tree, detail_by_id)
    elseif format == "tailwind-jsx" then output = render_tailwind_jsx(info, tree, detail_by_id)
    elseif format == "react" then output = render_react(info, tree, detail_by_id)
    elseif format == "vue" then output = render_vue(info, tree, detail_by_id)
    else output = render_component_map(file, tree, details) end
  end

  return {
    file = file,
    page_index = tree.page_index or page,
    format = format,
    node_count = #(tree.nodes or {}),
    output = output,
  }
end

return {
  name = "export",
  version = "0.4.0",
  description = "Export .fig pages into Markdown, Spec, SVG, JSX, Tailwind JSX, HTML, Vue, React, or Component Map",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "markdown", "spec", "svg", "jsx", "tailwind-jsx", "html", "vue", "react", "component-map" },
  },
  commands = {
    outline = {
      description = "Render a .fig page structure in any supported export format",
      run = run_outline,
    },
  },
  tools = {
    outline = {
      description = "Export a .fig page tree as Markdown, engineering Spec, rendered SVG, JSX, Tailwind JSX, HTML, Vue, React, or Component Map",
      input_schema = {
        type = "object",
        required = { "file" },
        properties = {
          file = { type = "string", description = "Path to the .fig document within workspace root" },
          page = { type = "integer", minimum = 0, default = 0, description = "0-based page index (default 0)" },
          format = {
            type = "string",
            enum = { "markdown", "spec", "svg", "jsx", "tailwind-jsx", "html", "vue", "react", "component-map" },
            default = "markdown",
            description = "Target export format (default markdown)",
          },
        },
      },
      run = run_outline,
    },
  },
}