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

local function escape_xml_attr(text)
  local s = tostring(text or "")
  s = string.gsub(s, "&", "&amp;")
  s = string.gsub(s, '"', "&quot;")
  s = string.gsub(s, "<", "&lt;")
  s = string.gsub(s, ">", "&gt;")
  return s
end

local function escape_html_text(text)
  local s = tostring(text or "")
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

local function to_pascal_case(kind)
  local raw = tostring(kind or "")
  local parts = {}
  for word in string.gmatch(raw, "[%a%d]+") do
    local first = string.upper(string.sub(word, 1, 1))
    local rest = string.lower(string.sub(word, 2))
    table.insert(parts, first .. rest)
  end
  local name = table.concat(parts, "")
  if name == "" or not string.match(name, "^[A-Z]") then
    return "Layer"
  end
  return name
end

local function html_tag_for_kind(kind)
  local upper = string.upper(tostring(kind or ""))
  if upper == "CANVAS" or upper == "SECTION" then
    return "section"
  elseif upper == "TEXT" then
    return "span"
  end
  return "div"
end

local function render_markdown(info, tree)
  local page_index = tree.page_index or 0
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "") and tree.page_name or ("Page " .. tostring(page_index))
  local page_count = info.page_count or 0
  local nodes = tree.nodes or {}

  local lines = {
    string.format("# %s (page %d of %d)", page_name, page_index, page_count),
    "",
  }

  if #nodes == 0 then
    table.insert(lines, "_No layers on this page._")
    return table.concat(lines, "\n")
  end

  for _, node in ipairs(nodes) do
    local depth = node.depth or 0
    local indent = string.rep("  ", depth)
    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local name = (type(node.name) == "string" and node.name ~= "") and node.name or "(unnamed)"
    local id = tostring(node.id or "")
    local child_count = node.child_count or 0
    table.insert(
      lines,
      string.format("%s- [%s] **%s** (`%s`, children: %d)", indent, kind, name, id, child_count)
    )
  end

  return table.concat(lines, "\n")
end

local function render_html(info, tree)
  local page_index = tree.page_index or 0
  local page_name = tree.page_name or ""
  local page_count = info.page_count or 0
  local nodes = tree.nodes or {}

  local lines = {
    string.format(
      '<article data-openpencil-page="%d" data-page-count="%d" data-page-name="%s">',
      page_index,
      page_count,
      escape_xml_attr(page_name)
    ),
  }

  local stack = {}
  local base_indent = 1

  for i, node in ipairs(nodes) do
    local depth = node.depth or 0
    while #stack > 0 and stack[#stack].depth >= depth do
      local top = table.remove(stack)
      table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
    end

    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "UNKNOWN"
    local tag = html_tag_for_kind(kind)
    local indent = string.rep("  ", base_indent + depth)
    local attrs = string.format(
      'data-id="%s" data-kind="%s" data-name="%s"',
      escape_xml_attr(node.id or ""),
      escape_xml_attr(kind),
      escape_xml_attr(node.name or "")
    )

    local next_node = nodes[i + 1]
    local has_children = next_node ~= nil and (next_node.depth or 0) > depth
    if has_children then
      table.insert(lines, string.format("%s<%s %s>", indent, tag, attrs))
      table.insert(stack, { depth = depth, tag = tag })
    else
      local text = escape_html_text(node.name or "")
      table.insert(lines, string.format("%s<%s %s>%s</%s>", indent, tag, attrs, text, tag))
    end
  end

  while #stack > 0 do
    local top = table.remove(stack)
    table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
  end

  table.insert(lines, "</article>")
  return table.concat(lines, "\n")
end

local function render_jsx(info, tree)
  local page_index = tree.page_index or 0
  local page_count = info.page_count or 0
  local nodes = tree.nodes or {}

  local lines = {
    string.format("// OpenPencil JSX structural outline (page %d of %d)", page_index, page_count),
    "export function PageOutline() {",
    "  return (",
  }

  if #nodes == 0 then
    table.insert(lines, string.format('    <Canvas pageIndex={%d} empty />', page_index))
    table.insert(lines, "  );")
    table.insert(lines, "}")
    return table.concat(lines, "\n")
  end

  local stack = {}
  local base_indent = 2

  for i, node in ipairs(nodes) do
    local depth = node.depth or 0
    while #stack > 0 and stack[#stack].depth >= depth do
      local top = table.remove(stack)
      table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
    end

    local kind = (type(node.kind) == "string" and node.kind ~= "") and node.kind or "Layer"
    local tag = to_pascal_case(kind)
    local indent = string.rep("  ", base_indent + depth)
    local attrs = string.format(
      'id="%s" kind="%s" name="%s"',
      escape_xml_attr(node.id or ""),
      escape_xml_attr(kind),
      escape_xml_attr(node.name or "")
    )

    local next_node = nodes[i + 1]
    local has_children = next_node ~= nil and (next_node.depth or 0) > depth
    if has_children then
      table.insert(lines, string.format("%s<%s %s>", indent, tag, attrs))
      table.insert(stack, { depth = depth, tag = tag })
    else
      local name_text = node.name or ""
      if name_text == "" then
        table.insert(lines, string.format("%s<%s %s />", indent, tag, attrs))
      else
        table.insert(lines, string.format("%s<%s %s>%s</%s>", indent, tag, attrs, escape_jsx_text(name_text), tag))
      end
    end
  end

  while #stack > 0 do
    local top = table.remove(stack)
    table.insert(lines, string.format("%s</%s>", string.rep("  ", base_indent + top.depth), top.tag))
  end

  table.insert(lines, "  );")
  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function render_svg(tree)
  local nodes = tree.nodes or {}
  local row_height = 28
  local margin = 16
  local width = 640
  local count = #nodes
  if count < 1 then
    count = 1
  end
  local height = margin * 2 + count * row_height
  if height > 4096 then
    height = 4096
  end

  local lines = {
    string.format(
      '<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d">',
      width,
      height,
      width,
      height
    ),
    string.format('  <rect x="0" y="0" width="%d" height="%d" fill="#0f172a"/>', width, height),
  }

  for i, node in ipairs(nodes) do
    local depth = node.depth or 0
    if depth > 10 then
      depth = 10
    end
    local x = margin + depth * 20
    local y = margin + (i - 1) * row_height
    if y + 22 > height then
      break
    end
    local bar_w = width - (x + margin)
    if bar_w < 40 then
      bar_w = 40
    end
    local kind = string.upper(tostring(node.kind or ""))
    local fill = "#334155"
    if kind == "CANVAS" then
      fill = "#1e293b"
    elseif kind == "FRAME" or kind == "SECTION" then
      fill = "#1d4ed8"
    elseif kind == "COMPONENT" or kind == "SYMBOL" or kind == "INSTANCE" then
      fill = "#7c3aed"
    elseif kind == "TEXT" then
      fill = "#0f766e"
    end
    table.insert(
      lines,
      string.format(
        '  <rect x="%d" y="%d" width="%d" height="20" rx="4" fill="%s" stroke="#94a3b8" stroke-width="1"><title>%s</title></rect>',
        x,
        y,
        bar_w,
        fill,
        escape_html_text(tostring(node.name or node.id or ""))
      )
    )
  end

  table.insert(lines, "</svg>")
  return table.concat(lines, "\n")
end

local function run_outline(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local page = 0
  if params.page ~= nil then
    page = parse_non_negative_int(params.page, "page")
  end

  local format = params.format or "markdown"
  if format ~= "markdown" and format ~= "jsx" and format ~= "html" and format ~= "svg" then
    error(string.format("unsupported export format: %s (expected markdown, jsx, html, or svg)", tostring(format)))
  end

  local info = op.info(file)
  local tree = op.tree(file, page, nil)
  local nodes = tree.nodes or {}

  local output
  if format == "markdown" then
    output = render_markdown(info, tree)
  elseif format == "html" then
    output = render_html(info, tree)
  elseif format == "jsx" then
    output = render_jsx(info, tree)
  else
    output = render_svg(tree)
  end

  return {
    file = file,
    page_index = tree.page_index or page,
    format = format,
    node_count = #nodes,
    output = output,
  }
end

return {
  name = "export",
  version = "0.3.0",
  description = "Export .fig page node trees into deterministic Markdown, JSX, HTML, or SVG wireframes",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "markdown", "jsx", "html", "svg" },
  },
  commands = {
    outline = {
      description = "Render a .fig page structure as markdown, jsx, html, or svg",
      run = run_outline,
    },
  },
  tools = {
    outline = {
      description = "Export a .fig page tree as deterministic Markdown, JSX, HTML, or wireframe SVG",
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
            default = 0,
            description = "0-based page index (default 0)",
          },
          format = {
            type = "string",
            enum = { "markdown", "jsx", "html", "svg" },
            default = "markdown",
            description = "Output outline format (default markdown)",
          },
        },
      },
      run = run_outline,
    },
  },
}