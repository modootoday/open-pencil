local MAX_RENDER_DIM = 4096
local fmt, ins = string.format, table.insert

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
  storybook = true,
}

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(fmt("%s must be a non-negative integer", field_name))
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
  return fmt("#%02x%02x%02x", to_byte(color.r), to_byte(color.g), to_byte(color.b))
end

local function color_to_hex(color)
  local r, g, b = to_byte(color.r), to_byte(color.g), to_byte(color.b)
  local a = to_byte(color.a ~= nil and color.a or 1)
  if a >= 255 then return fmt("#%02x%02x%02x", r, g, b) end
  return fmt("#%02x%02x%02x%02x", r, g, b, a)
end

local function strip_xml_ctrl(text)
  return string.gsub(tostring(text or ""), "[%z\1-\8\11\12\14-\31]", "")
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

local function escape_ts_string(text)
  local s = strip_xml_ctrl(text)
  s = string.gsub(s, "\\", "\\\\")
  s = string.gsub(s, '"', '\\"')
  s = string.gsub(s, "\r", "\\r")
  s = string.gsub(s, "\n", "\\n")
  return s
end

local function fmt_num(num)
  local n = tonumber(num) or 0
  if not is_finite(n) then return "0" end
  if math.floor(n) == n and math.abs(n) < 1e12 then return fmt("%d", n) end
  local s = string.gsub(fmt("%.2f", n), "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
end

local function fmt_opacity(op_val)
  local s = string.gsub(fmt("%.3f", clamp01(op_val)), "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
end

local function to_pascal_case(kind)
  local parts = {}
  for word in string.gmatch(tostring(kind or ""), "[%a%d]+") do
    ins(parts, string.upper(string.sub(word, 1, 1)) .. string.lower(string.sub(word, 2)))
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
  local lines = {
    fmt("# %s (page %d of %d)", page_name, page_index, info.page_count or 0), "",
  }
  if #nodes == 0 then
    ins(lines, "_No layers on this page._")
    return table.concat(lines, "\n")
  end
  for _, node in ipairs(nodes) do
    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local name = (type(node.name) == "string" and node.name ~= "") and node.name or "(unnamed)"
    ins(lines, fmt("%s- [%s] **%s** (`%s`, children: %d)", string.rep("  ", node.depth or 0), kind, name, tostring(node.id or ""), node.child_count or 0))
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
    fmt("# Design Spec: %s", page_name), "",
    fmt("- **Source**: `%s`", file),
    fmt("- **Page**: %d of %d", page_index, info.page_count or 1),
    fmt("- **Nodes on Page**: %d", #details),
    fmt("- **Components**: %d", #components),
    fmt("- **Fonts**: %d", #fonts), "",
  }
  if #components > 0 then
    ins(lines, "## Components")
    for _, c in ipairs(components) do
      ins(lines, fmt("- **%s** (`%s`, kind: %s, variants: %d)", c.name or "", c.id or "", c.kind or "", c.variant_count or 0))
    end
    ins(lines, "")
  end
  if #fonts > 0 then
    ins(lines, "## Typography Inventory")
    for _, f in ipairs(fonts) do
      ins(lines, fmt("- %s / %s (%d usage(s))", f.family or "", f.style or "", f.usage_count or 0))
    end
    ins(lines, "")
  end
  if #specs > 0 then
    ins(lines, "## Annotations & Specs")
    for _, s in ipairs(specs) do
      ins(lines, fmt("- **%s** (`%s`, status: %s): %s", s.name or "", s.node_id or "", s.status or "none", s.text_preview or ""))
    end
    ins(lines, "")
  end
  ins(lines, "## Layer Specifications")
  for _, d in ipairs(details) do
    local parts = { fmt("[%s] **%s** (`%s`)", d.kind or "LAYER", d.name or "(unnamed)", d.id or "") }
    if type(d.bounds) == "table" then
      ins(parts, fmt("bounds=(%s, %s, %sx%s)", fmt_num(d.bounds.x), fmt_num(d.bounds.y), fmt_num(d.bounds.width), fmt_num(d.bounds.height)))
    end
    local fill_col = first_visible_solid(d.fills)
    if fill_col ~= nil then ins(parts, "fill=" .. color_to_hex(fill_col)) end
    local stroke_col = first_visible_solid(d.strokes)
    if stroke_col ~= nil then ins(parts, "stroke=" .. color_to_hex(stroke_col)) end
    if d.corner_radius ~= nil and d.corner_radius > 0 then ins(parts, "radius=" .. fmt_num(d.corner_radius)) end
    if type(d.layout) == "table" then
      ins(parts, fmt("layout=%s gap=%s pad=%s/%s/%s/%s", tostring(d.layout.mode or "NONE"), fmt_num(d.layout.item_spacing), fmt_num(d.layout.padding_top), fmt_num(d.layout.padding_right), fmt_num(d.layout.padding_bottom), fmt_num(d.layout.padding_left)))
    end
    if type(d.text) == "table" then
      ins(parts, fmt('font="%s %s" size=%s', tostring(d.text.font_family or ""), tostring(d.text.font_style or ""), fmt_num(d.text.font_size)))
    end
    ins(lines, fmt("%s- %s", string.rep("  ", d.depth or 0), table.concat(parts, " | ")))
  end
  return table.concat(lines, "\n")
end

local function build_inline_css_style(detail)
  if type(detail) ~= "table" then return nil end
  local props = {}
  if type(detail.bounds) == "table" then
    if is_finite(detail.bounds.width) and detail.bounds.width > 0 then ins(props, fmt("width: %spx", fmt_num(detail.bounds.width))) end
    if is_finite(detail.bounds.height) and detail.bounds.height > 0 then ins(props, fmt("height: %spx", fmt_num(detail.bounds.height))) end
  end
  if detail.opacity ~= nil and detail.opacity < 1 then ins(props, fmt("opacity: %s", fmt_opacity(detail.opacity))) end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then
    ins(props, fmt("%s: %s", string.upper(tostring(detail.kind or "")) == "TEXT" and "color" or "background-color", color_to_hex(fill_col)))
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then ins(props, fmt("border-radius: %spx", fmt_num(detail.corner_radius))) end
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    ins(props, "display: flex")
    ins(props, detail.layout.mode == "HORIZONTAL" and "flex-direction: row" or "flex-direction: column")
    ins(props, fmt("gap: %spx", fmt_num(detail.layout.item_spacing)))
  end
  return #props > 0 and table.concat(props, "; ") or nil
end

local function tailwind_classes(detail)
  if type(detail) ~= "table" then return "" end
  local classes = {}
  local kind = string.upper(tostring(detail.kind or ""))
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    ins(classes, "flex")
    ins(classes, detail.layout.mode == "HORIZONTAL" and "flex-row" or "flex-col")
    if (detail.layout.item_spacing or 0) > 0 then ins(classes, fmt("gap-[%spx]", fmt_num(detail.layout.item_spacing))) end
    local pt, pr, pb, pl = tonumber(detail.layout.padding_top) or 0, tonumber(detail.layout.padding_right) or 0, tonumber(detail.layout.padding_bottom) or 0, tonumber(detail.layout.padding_left) or 0
    if pt == pr and pr == pb and pb == pl and pt > 0 then
      ins(classes, fmt("p-[%spx]", fmt_num(pt)))
    elseif pt > 0 or pr > 0 or pb > 0 or pl > 0 then
      ins(classes, fmt("pt-[%spx] pr-[%spx] pb-[%spx] pl-[%spx]", fmt_num(pt), fmt_num(pr), fmt_num(pb), fmt_num(pl)))
    end
  end
  if type(detail.bounds) == "table" then
    if (detail.bounds.width or 0) > 0 then ins(classes, fmt("w-[%spx]", fmt_num(detail.bounds.width))) end
    if (detail.bounds.height or 0) > 0 then ins(classes, fmt("h-[%spx]", fmt_num(detail.bounds.height))) end
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then ins(classes, fmt("rounded-[%spx]", fmt_num(detail.corner_radius))) end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then ins(classes, fmt("%s-[%s]", kind == "TEXT" and "text" or "bg", color_to_hex(fill_col))) end
  local stroke_col = first_visible_solid(detail.strokes)
  if stroke_col ~= nil then ins(classes, fmt("border border-[%s]", color_to_hex(stroke_col))) end
  if type(detail.text) == "table" and detail.text.font_size ~= nil then ins(classes, fmt("text-[%spx]", fmt_num(detail.text.font_size))) end
  return table.concat(classes, " ")
end

local function react_style_literal(detail)
  if type(detail) ~= "table" then return nil end
  local fields = {}
  if type(detail.bounds) == "table" then
    if (detail.bounds.width or 0) > 0 then ins(fields, fmt("width: %s", fmt_num(detail.bounds.width))) end
    if (detail.bounds.height or 0) > 0 then ins(fields, fmt("height: %s", fmt_num(detail.bounds.height))) end
  end
  local fill_col = first_visible_solid(detail.fills)
  if fill_col ~= nil then
    local key = string.upper(tostring(detail.kind or "")) == "TEXT" and "color" or "backgroundColor"
    ins(fields, fmt('%s: "%s"', key, color_to_hex(fill_col)))
  end
  if detail.corner_radius ~= nil and detail.corner_radius > 0 then ins(fields, fmt("borderRadius: %s", fmt_num(detail.corner_radius))) end
  if type(detail.layout) == "table" and detail.layout.mode ~= "NONE" then
    ins(fields, 'display: "flex"')
    ins(fields, fmt('flexDirection: "%s"', detail.layout.mode == "HORIZONTAL" and "row" or "column"))
    ins(fields, fmt("gap: %s", fmt_num(detail.layout.item_spacing)))
  end
  return #fields > 0 and ("{ " .. table.concat(fields, ", ") .. " }") or nil
end

local function render_tag_tree(lines, nodes, base_indent, make_node_spec)
  local stack = {}
  for i, node in ipairs(nodes) do
    local depth = node.depth or 0
    while #stack > 0 and stack[#stack].depth >= depth do
      local top = table.remove(stack)
      ins(lines, fmt("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
    end
    local tag, attrs, leaf_text, self_close = make_node_spec(node)
    local indent = string.rep("  ", base_indent + depth)
    local next_node = nodes[i + 1]
    local has_children = next_node ~= nil and (next_node.depth or 0) > depth
    if has_children then
      ins(lines, fmt("%s<%s %s>", indent, tag, attrs))
      ins(stack, { depth = depth, tag = tag })
    elseif self_close and leaf_text == "" then
      ins(lines, fmt("%s<%s %s />", indent, tag, attrs))
    else
      ins(lines, fmt("%s<%s %s>%s</%s>", indent, tag, attrs, leaf_text, tag))
    end
  end
  while #stack > 0 do
    local top = table.remove(stack)
    ins(lines, fmt("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
  end
end

local function render_html(info, tree, detail_by_id)
  local lines = {
    fmt('<article data-openpencil-page="%d" data-page-count="%d" data-page-name="%s">', tree.page_index or 0, info.page_count or 0, escape_xml_attr(tree.page_name or "")),
  }
  render_tag_tree(lines, tree.nodes or {}, 1, function(node)
    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local detail = detail_by_id[node.id or ""]
    local attrs = fmt('data-id="%s" data-kind="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(kind), escape_xml_attr(node.name or ""))
    local style_str = build_inline_css_style(detail)
    if style_str ~= nil then attrs = attrs .. fmt(' style="%s"', escape_xml_attr(style_str)) end
    local text = (detail and detail.text and detail.text.characters) or node.name or ""
    return html_tag_for_kind(kind), attrs, escape_html_text(text), false
  end)
  ins(lines, "</article>")
  return table.concat(lines, "\n")
end

local function render_jsx(info, tree)
  local page_index = tree.page_index or 0
  local nodes = tree.nodes or {}
  local lines = {
    fmt("// OpenPencil JSX structural outline (page %d of %d)", page_index, info.page_count or 0),
    "export function PageOutline() {",
    "  return (",
  }
  if #nodes == 0 then
    ins(lines, fmt("    <Canvas pageIndex={%d} empty />", page_index))
  else
    render_tag_tree(lines, nodes, 2, function(node)
      local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "Layer"
      local attrs = fmt('id="%s" kind="%s" name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(kind), escape_xml_attr(node.name or ""))
      return to_pascal_case(kind), attrs, escape_jsx_text(node.name or ""), true
    end)
  end
  ins(lines, "  );")
  ins(lines, "}")
  return table.concat(lines, "\n")
end

local function render_tailwind_jsx(info, tree, detail_by_id)
  local lines = {
    fmt("// OpenPencil Tailwind JSX export (page %d of %d)", tree.page_index or 0, info.page_count or 0),
    "export function PageDesign() {",
    "  return (",
  }
  render_tag_tree(lines, tree.nodes or {}, 2, function(node)
    local kind = string.upper(tostring(node.kind or ""))
    local tag = kind == "TEXT" and "span" or (kind == "CANVAS" and "section" or "div")
    local detail = detail_by_id[node.id or ""]
    local attrs = fmt('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local cls = tailwind_classes(detail)
    if cls ~= "" then attrs = attrs .. fmt(' className="%s"', escape_xml_attr(cls)) end
    local text = (detail and detail.text and detail.text.characters) or ""
    return tag, attrs, escape_jsx_text(text), true
  end)
  ins(lines, "  );")
  ins(lines, "}")
  return table.concat(lines, "\n")
end

local function render_react(info, tree, detail_by_id)
  local lines = {
    'import React from "react";',
    fmt("// OpenPencil React component export (page %d of %d)", tree.page_index or 0, info.page_count or 0),
    "export function PageComponent(): React.ReactElement {",
    "  return (",
  }
  render_tag_tree(lines, tree.nodes or {}, 2, function(node)
    local kind = string.upper(tostring(node.kind or ""))
    local tag = kind == "TEXT" and "span" or (kind == "CANVAS" and "section" or "div")
    local detail = detail_by_id[node.id or ""]
    local attrs = fmt('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local style_obj = react_style_literal(detail)
    if style_obj ~= nil then attrs = attrs .. fmt(" style={%s}", style_obj) end
    local text = (detail and detail.text and detail.text.characters) or ""
    return tag, attrs, escape_jsx_text(text), true
  end)
  ins(lines, "  );")
  ins(lines, "}")
  return table.concat(lines, "\n")
end

local function render_vue(info, tree, detail_by_id)
  local lines = { "<template>" }
  render_tag_tree(lines, tree.nodes or {}, 1, function(node)
    local detail = detail_by_id[node.id or ""]
    local attrs = fmt('data-id="%s" data-name="%s"', escape_xml_attr(node.id or ""), escape_xml_attr(node.name or ""))
    local style_str = build_inline_css_style(detail)
    if style_str ~= nil then attrs = attrs .. fmt(' style="%s"', escape_xml_attr(style_str)) end
    local text = (detail and detail.text and detail.text.characters) or node.name or ""
    return html_tag_for_kind(node.kind), attrs, escape_html_text(text), false
  end)
  ins(lines, "</template>")
  ins(lines, "")
  ins(lines, '<script setup lang="ts">')
  ins(lines, fmt("// OpenPencil Vue 3 export (page %d of %d)", tree.page_index or 0, info.page_count or 0))
  ins(lines, "</script>")
  return table.concat(lines, "\n")
end

local function render_component_map(file, tree, details, params)
  local page_index, page_name = tree.page_index or 0, tree.page_name or ""
  local components = openpencil.components(file) or {}
  local bindings = openpencil.bindings(file, page_index) or {}
  local instances = {}
  for _, d in ipairs(details) do
    local kind = string.upper(tostring(d.kind or ""))
    if kind == "INSTANCE" or kind == "COMPONENT" or kind == "SYMBOL" or kind == "STATE_GROUP" then
      ins(instances, { id = d.id, name = d.name, kind = d.kind, bounds = d.bounds, bound_variables = d.bound_variables })
    end
  end
  local md_lines = {
    fmt("# Component Map: %s (page %d)", page_name ~= "" and page_name or ("Page " .. page_index), page_index), "",
    fmt("- **Components**: %d | **Instances**: %d | **Bindings**: %d", #components, #instances, #bindings), "",
  }
  for _, c in ipairs(components) do
    ins(md_lines, fmt("- [COMPONENT] **%s** (`%s`, kind: %s, variants: %d)", c.name or "", c.id or "", c.kind or "", c.variant_count or 0))
  end
  for _, inst in ipairs(instances) do
    ins(md_lines, fmt("- [%s] **%s** (`%s`)", inst.kind or "INSTANCE", inst.name or "", inst.id or ""))
  end
  local md = table.concat(md_lines, "\n")
  if params and (params.markdown == true or params.inventory_format == "markdown" or params.output_format == "markdown") then
    return md
  end
  return {
    page_index = page_index, page_name = page_name,
    component_count = #components, instance_count = #instances, binding_count = #bindings,
    components = components, instances = instances, bindings = bindings, markdown = md,
  }
end

local function render_storybook(file, info, tree, details)
  local page_index = tree.page_index or 0
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "") and tree.page_name or ("Page " .. page_index)
  local comps, page_comps = openpencil.components(file) or {}, {}
  for _, c in ipairs(comps) do if (c.page_index or 0) == page_index then ins(page_comps, c) end end
  if #page_comps == 0 then page_comps = comps end
  local primary, variants, seen = nil, {}, {}
  for _, c in ipairs(page_comps) do
    local n = tostring(c.name or "")
    if n ~= "" then primary = primary or n; if not seen[n] then seen[n] = true; ins(variants, n) end end
  end
  local txt, bg, w, h, first_l = nil, nil, "240", "48", nil
  for _, d in ipairs(details) do
    if string.upper(tostring(d.kind or "")) ~= "CANVAS" and first_l == nil then first_l = d.name end
    if txt == nil and type(d.text) == "table" and (d.text.characters or "") ~= "" then txt = d.text.characters end
    if bg == nil then local col = first_visible_solid(d.fills); if col then bg = color_to_hex6(col) end end
    if type(d.bounds) == "table" and (d.bounds.width or 0) > 0 and w == "240" then w, h = fmt_num(d.bounds.width), fmt_num(d.bounds.height) end
  end
  primary = primary or (first_l and first_l ~= "" and first_l) or page_name
  local comp_id = to_pascal_case(primary)
  if #variants == 0 then variants = { "default" } end
  local v_opts = {}
  for _, v in ipairs(variants) do ins(v_opts, fmt('"%s"', escape_ts_string(v))) end
  local dl, dbg, dv = escape_ts_string(txt or primary), escape_ts_string(bg or "#ffffff"), escape_ts_string(variants[1])
  local lines = {
    'import type { Meta, StoryObj } from "@storybook/react";', 'import React from "react";',
    fmt("export interface %sProps { label?: string; variant?: %s; backgroundColor?: string; disabled?: boolean; width?: number; height?: number; }", comp_id, table.concat(v_opts, " | ")),
    fmt('export function %s({ label = "%s", variant = "%s", backgroundColor = "%s", disabled = false, width = %s, height = %s }: %sProps): React.ReactElement {', comp_id, dl, dv, dbg, w, h, comp_id),
    '  return <div data-variant={variant} aria-disabled={disabled} style={{ width, height, backgroundColor, opacity: disabled ? 0.5 : 1 }}>{label}</div>;',
    "}",
    fmt('const meta = { title: "OpenPencil/%s/%s", component: %s, tags: ["autodocs"], argTypes: { variant: { control: "select", options: [%s] }, backgroundColor: { control: "color" }, disabled: { control: "boolean" } }, args: { label: "%s", variant: "%s", backgroundColor: "%s", disabled: false } } satisfies Meta<typeof %s>;',
      escape_ts_string(page_name), comp_id, comp_id, table.concat(v_opts, ", "), dl, dv, dbg, comp_id),
    "export default meta;", "type Story = StoryObj<typeof meta>;",
    fmt('export const Default: Story = { args: { label: "%s", variant: "%s" } };', dl, dv),
  }
  local used = { Default = true }
  for _, v in ipairs(variants) do
    local en = to_pascal_case(v)
    if not used[en] then used[en] = true; local ev = escape_ts_string(v); ins(lines, fmt('export const %s: Story = { args: { label: "%s", variant: "%s" } };', en, ev, ev)) end
  end
  return table.concat(lines, "\n")
end

local function render_wireframe_fallback_svg(tree)
  local nodes = tree.nodes or {}
  local width, margin, row_height = 640, 16, 28
  local height = math.min(MAX_RENDER_DIM, margin * 2 + math.max(1, #nodes) * row_height)
  local lines = {
    fmt('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d">', width, height, width, height),
    fmt('  <rect x="0" y="0" width="%d" height="%d" fill="#0f172a"/>', width, height),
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
    ins(lines, fmt('  <rect x="%d" y="%d" width="%d" height="20" rx="4" fill="%s" stroke="#94a3b8" stroke-width="1"><title>%s</title></rect>', x, y, bar_w, fill, escape_html_text(node.name or node.id or "")))
  end
  ins(lines, "</svg>")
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
        ins(drawable, { detail = d, kind = kind, x = x, y = y, w = w, h = h, node_opacity = clamp01(node_op) })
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
    fmt('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="%s %s %s %s">', svg_w, svg_h, fmt_num(vb_x), fmt_num(vb_y), fmt_num(vb_w), fmt_num(vb_h)),
    fmt('  <rect x="%s" y="%s" width="%s" height="%s" fill="#f1f5f9"/>', fmt_num(vb_x), fmt_num(vb_y), fmt_num(vb_w), fmt_num(vb_h)),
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
        ins(lines, fmt('  <text x="%s" y="%s" font-family="%s, sans-serif" font-size="%s" fill="%s" fill-opacity="%s">%s</text>', fmt_num(item.x), fmt_num(item.y + font_size), escape_xml_attr(font_family), fmt_num(font_size), text_fill, fmt_opacity((fill_alpha or 1) * item.node_opacity), escape_html_text(first_line)))
      end
    else
      local fill_attr = fill_col ~= nil and fmt('fill="%s" fill-opacity="%s"', color_to_hex6(fill_col), fmt_opacity(fill_alpha * item.node_opacity)) or (stroke_col == nil and 'fill="none" stroke="#cbd5e1" stroke-width="1"' or 'fill="none"')
      local stroke_attr = ""
      if stroke_col ~= nil then
        local sw = tonumber(d.stroke_weight) or 1
        if not is_finite(sw) or sw < 0 then sw = 1 end
        stroke_attr = fmt(' stroke="%s" stroke-opacity="%s" stroke-width="%s"', color_to_hex6(stroke_col), fmt_opacity(stroke_alpha * item.node_opacity), fmt_num(sw))
      end
      if item.kind == "ELLIPSE" then
        ins(lines, fmt('  <ellipse cx="%s" cy="%s" rx="%s" ry="%s" %s%s/>', fmt_num(item.x + item.w / 2), fmt_num(item.y + item.h / 2), fmt_num(item.w / 2), fmt_num(item.h / 2), fill_attr, stroke_attr))
      else
        local rx_attr = (is_finite(d.corner_radius) and d.corner_radius > 0) and fmt(' rx="%s"', fmt_num(math.min(d.corner_radius, item.w / 2, item.h / 2))) or ""
        ins(lines, fmt('  <rect x="%s" y="%s" width="%s" height="%s"%s %s%s/>', fmt_num(item.x), fmt_num(item.y), fmt_num(item.w), fmt_num(item.h), rx_attr, fill_attr, stroke_attr))
      end
    end
  end
  ins(lines, "</svg>")
  return table.concat(lines, "\n")
end

local function run_outline(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then error("missing required parameter: file") end
  local page = params.page ~= nil and parse_non_negative_int(params.page, "page") or 0
  local format = params.format or "markdown"
  if not SUPPORTED_FORMATS[format] then
    error(fmt("unsupported export format: %s (expected markdown, spec, svg, jsx, tailwind-jsx, html, vue, react, component-map, or storybook)", tostring(format)))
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
    elseif format == "storybook" then output = render_storybook(file, info, tree, details)
    else output = render_component_map(file, tree, details, params) end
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
  version = "0.5.0",
  description = "Export .fig pages into Markdown, Spec, SVG, JSX, Tailwind JSX, HTML, Vue, React, Component Map, or Storybook",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "markdown", "spec", "svg", "jsx", "tailwind-jsx", "html", "vue", "react", "component-map", "storybook" },
  },
  commands = {
    outline = { description = "Render a .fig page structure in any supported export format", run = run_outline },
  },
  tools = {
    outline = {
      description = "Export a .fig page tree as Markdown, engineering Spec, rendered SVG, JSX, Tailwind JSX, HTML, Vue, React, Component Map, or Storybook stories",
      input_schema = {
        type = "object",
        required = { "file" },
        properties = {
          file = { type = "string", description = "Path to the .fig document within workspace root" },
          page = { type = "integer", minimum = 0, default = 0, description = "0-based page index (default 0)" },
          format = {
            type = "string",
            enum = { "markdown", "spec", "svg", "jsx", "tailwind-jsx", "html", "vue", "react", "component-map", "storybook" },
            default = "markdown",
            description = "Target export format (default markdown)",
          },
          inventory_format = {
            type = "string",
            enum = { "json", "markdown" },
            default = "json",
            description = "Optional output shape when format is component-map",
          },
        },
      },
      run = run_outline,
    },
  },
}
