local fmt, ins = string.format, table.insert
local DEFAULT_MAX_DEPTH = 8
local DEFAULT_MIN_TEXT_SIZE = 12
local DEFAULT_AA_TOUCH_SIZE = 24
local DEFAULT_AAA_TOUCH_SIZE = 44
local PILL_RADIUS = 9999

local R_CAT = {
  { id = "empty-page", category = "structure", severity = "warning", description = "Page has no child layers", presets = { "minimal", "recommended", "strict" } },
  { id = "excessive-depth", category = "structure", severity = "warning", description = "Layer depth exceeds max_depth", presets = { "recommended", "strict" } },
  { id = "unnamed-layer", category = "naming", severity = "warning", description = "Layer has an empty name", presets = { "minimal", "recommended", "strict" } },
  { id = "duplicate-sibling-name", category = "naming", severity = "warning", description = "Sibling layers share identical name", presets = { "recommended", "strict" } },
  { id = "zero-opacity-visible", category = "structure", severity = "warning", description = "Visible layer has opacity <= 0", presets = { "recommended", "strict" } },
  { id = "non-integer-bounds", category = "layout", severity = "warning", description = "Layer bounds have sub-pixel coordinates", presets = { "recommended", "strict" } },
  { id = "unbound-solid-fill", category = "design-tokens", severity = "warning", description = "Solid fill lacks bound color variable", presets = { "strict", "design-system" } },
  { id = "color-contrast", category = "accessibility", severity = "error", description = "Text contrast fails WCAG 2.1 AA/AAA", presets = { "recommended", "strict", "a11y" } },
  { id = "min-text-size", category = "accessibility", severity = "warning", description = "Text size is below 12px minimum", presets = { "recommended", "strict", "a11y" } },
  { id = "touch-target-size", category = "accessibility", severity = "warning", description = "Control target below 24px AA / 44px AAA", presets = { "recommended", "strict", "a11y" } },
  { id = "consistent-spacing", category = "layout", severity = "warning", description = "Spacing off scale or 4px grid", presets = { "recommended", "strict", "design-system" } },
  { id = "consistent-radius", category = "layout", severity = "warning", description = "Corner radius off standard scale", presets = { "recommended", "strict", "design-system" } },
  { id = "no-empty-frames", category = "structure", severity = "warning", description = "Empty frame with no fill", presets = { "recommended", "strict" } },
  { id = "no-groups", category = "structure", severity = "warning", description = "Prefer frames over groups", presets = { "recommended", "strict" } },
  { id = "no-hidden-layers", category = "structure", severity = "warning", description = "Hidden layer may be unused", presets = { "recommended", "strict" } },
  { id = "prefer-auto-layout", category = "layout", severity = "warning", description = "Multi-child frame lacks auto layout", presets = { "recommended", "strict" } },
  { id = "text-style-required", category = "typography", severity = "warning", description = "Text lacks typography token binding", presets = { "strict", "design-system" } },
  { id = "effect-style-required", category = "design-tokens", severity = "warning", description = "Effects lack shared preset binding", presets = { "strict", "design-system" } },
  { id = "no-detached-instances", category = "components", severity = "warning", description = "Component-like frame is not an instance", presets = { "strict", "design-system" } },
}
local RULE_CATALOG = R_CAT

local KNOWN_RULES, ALL_RULE_IDS = {}, {}
local PRESETS = { minimal = {}, recommended = {}, strict = {}, a11y = {}, ["design-system"] = {} }
local PRESET_LISTS = { minimal = {}, recommended = {}, strict = {}, a11y = {}, ["design-system"] = {} }

for _, r in ipairs(RULE_CATALOG) do
  KNOWN_RULES[r.id] = r
  ins(ALL_RULE_IDS, r.id)
  for _, p in ipairs(r.presets) do
    PRESETS[p][r.id] = true
    ins(PRESET_LISTS[p], r.id)
  end
end

local SPACING_SCALE = {
  [0] = true, [1] = true, [2] = true, [4] = true, [8] = true, [12] = true,
  [16] = true, [20] = true, [24] = true, [32] = true, [40] = true, [48] = true,
  [56] = true, [64] = true, [80] = true, [96] = true, [128] = true,
}
local RADIUS_SCALE = {
  [0] = true, [2] = true, [4] = true, [6] = true, [8] = true,
  [12] = true, [16] = true, [20] = true, [24] = true, [32] = true,
}
local CONTROL_WORDS = {
  button = true, btn = true, link = true, cta = true, checkbox = true,
  radio = true, switch = true, toggle = true, input = true, select = true,
  dropdown = true, menu = true, tab = true, chip = true, tag = true,
  close = true, dismiss = true, action = true,
}
local COMPONENT_NAME_PREFIXES = {
  "^button", "^btn", "^input", "^field", "^text%-?field",
  "^card", "^modal", "^dialog", "^icon", "^avatar", "^badge",
  "^nav", "^menu", "^tab", "^header", "^footer", "^sidebar",
  "^list", "^item", "^row", "^chip", "^tag", "^label",
  "^tooltip", "^popover", "^dropdown",
}
local BOX_TYPES = {
  FRAME = true, RECTANGLE = true, ROUNDED_RECTANGLE = true,
  COMPONENT = true, COMPONENT_SET = true, SYMBOL = true, STATE_GROUP = true, INSTANCE = true,
}
local TOUCH_KINDS = {
  FRAME = true, COMPONENT = true, SYMBOL = true, INSTANCE = true,
  RECTANGLE = true, ROUNDED_RECTANGLE = true, ELLIPSE = true,
}
local RADIUS_KINDS = {
  RECTANGLE = true, ROUNDED_RECTANGLE = true, FRAME = true,
  COMPONENT = true, SYMBOL = true, INSTANCE = true,
}

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function is_finite(num)
  return type(num) == "number" and num == num and num ~= math.huge and num ~= -math.huge
end

local function clamp01(num)
  local n = tonumber(num) or 0
  if not is_finite(n) or n < 0 then return 0 end
  return n > 1 and 1 or n
end

local function round_int(num)
  return num >= 0 and math.floor(num + 0.5) or math.ceil(num - 0.5)
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(fmt("%s must be a non-negative integer", field_name))
  end
  return num
end

local function is_non_integer(num)
  return is_finite(num) and math.abs(num - round_int(num)) > 1e-4
end

local function is_multiple_of(value, base, tolerance)
  if base <= 0 then return false end
  local rem = value % base
  return rem < tolerance or (base - rem) < tolerance
end

local function emit(ctx, rule_id, node_id, node_name, message, extra)
  local entry = {
    rule = rule_id,
    severity = KNOWN_RULES[rule_id].severity,
    page_index = ctx.page_idx,
    page_name = ctx.page_name,
    node_id = node_id,
    node_name = node_name,
    message = message,
  }
  if type(extra) == "table" then
    for k, v in pairs(extra) do entry[k] = v end
  end
  ins(ctx.issues, entry)
end

local function split_name_words(name)
  local s = string.gsub(string.gsub(tostring(name or ""), "([a-z%d])([A-Z])", "%1 %2"), "([a-zA-Z])(%d)", "%1 %2")
  local words = {}
  for w in string.gmatch(string.lower(s), "[a-z%d]+") do ins(words, w) end
  return words
end

local function is_plural_control_word(word)
  return #word > 1 and string.sub(word, -1) == "s" and CONTROL_WORDS[string.sub(word, 1, -2)] == true
end

local function is_interactive_name(name)
  for _, w in ipairs(split_name_words(name)) do
    if CONTROL_WORDS[w] or is_plural_control_word(w) then return true end
  end
  return false
end

local function is_plural_only_control_group(name, child_count)
  if (child_count or 0) < 2 then return false end
  local has_plural = false
  for _, w in ipairs(split_name_words(name)) do
    if CONTROL_WORDS[w] then return false end
    if is_plural_control_word(w) then has_plural = true end
  end
  return has_plural
end

local function looks_like_component_name(name)
  local lower = string.lower(tostring(name or ""))
  for _, pat in ipairs(COMPONENT_NAME_PREFIXES) do
    if string.match(lower, pat) ~= nil then return true end
  end
  return false
end

local function resolve_active_rules(params)
  if type(params.rule) == "string" and not is_blank(params.rule) then
    local selected = {}
    for part in string.gmatch(params.rule, "[^,%s]+") do
      if KNOWN_RULES[part] == nil then error(fmt("unknown lint rule: %s", part)) end
      selected[part] = true
    end
    return selected, "custom"
  end
  local preset_name = (type(params.preset) == "string" and not is_blank(params.preset)) and string.lower(params.preset) or "recommended"
  local preset_set = PRESETS[preset_name]
  if preset_set == nil then
    error(fmt("unknown lint preset: %s (expected minimal, recommended, strict, a11y, or design-system)", preset_name))
  end
  return preset_set, preset_name
end

local function unwrap_details(res)
  if type(res) ~= "table" then return {} end
  return type(res.nodes) == "table" and res.nodes or res
end

local function index_bindings(bindings_list)
  local fill_bound, text_bound, effect_bound = {}, {}, {}
  if type(bindings_list) ~= "table" then return fill_bound, text_bound, effect_bound end
  for _, entry in ipairs(bindings_list) do
    if type(entry) == "table" and type(entry.node_id) == "string" then
      local field = string.lower(tostring(entry.field or ""))
      if string.find(field, "fill", 1, true) ~= nil or field == "" then fill_bound[entry.node_id] = true end
      if string.find(field, "font", 1, true) ~= nil or string.find(field, "text", 1, true) ~= nil
        or string.find(field, "line_height", 1, true) ~= nil or string.find(field, "letter_spacing", 1, true) ~= nil
      then text_bound[entry.node_id] = true end
      if string.find(field, "effect", 1, true) ~= nil or string.find(field, "shadow", 1, true) ~= nil
        or string.find(field, "blur", 1, true) ~= nil
      then effect_bound[entry.node_id] = true end
    end
  end
  return fill_bound, text_bound, effect_bound
end

local function has_visible_solid_fill(node)
  if type(node.fills) ~= "table" then return false end
  for _, p in ipairs(node.fills) do
    if type(p) == "table" and string.upper(tostring(p.kind or "SOLID")) == "SOLID"
      and p.visible ~= false and (p.opacity == nil or p.opacity > 0)
    then return true end
  end
  return false
end

local function composite_over(fg, bg, alpha)
  local a = clamp01(alpha)
  local inv = 1 - a
  return {
    r = clamp01((fg.r or 0) * a + (bg.r or 0) * inv),
    g = clamp01((fg.g or 0) * a + (bg.g or 0) * inv),
    b = clamp01((fg.b or 0) * a + (bg.b or 0) * inv),
    a = 1,
  }
end

local function srgb_lin(c)
  local v = clamp01(c)
  return v <= 0.04045 and (v / 12.92) or (((v + 0.055) / 1.055) ^ 2.4)
end

local function relative_luminance(c)
  return 0.2126 * srgb_lin(c.r) + 0.7152 * srgb_lin(c.g) + 0.0722 * srgb_lin(c.b)
end

local function wcag_contrast_ratio(fg, bg)
  local l1, l2 = relative_luminance(fg), relative_luminance(bg)
  return (math.max(l1, l2) + 0.05) / (math.min(l1, l2) + 0.05)
end

local function flatten_fills(fills)
  if type(fills) ~= "table" then return { color = { r = 0, g = 0, b = 0, a = 1 }, alpha = 0 } end
  local coat_c, coat_a, unresolved = { r = 0, g = 0, b = 0, a = 1 }, 0, false
  for _, p in ipairs(fills) do
    if type(p) == "table" and p.visible ~= false then
      local pa = clamp01(p.opacity ~= nil and p.opacity or 1)
      local kind = string.upper(tostring(p.kind or "SOLID"))
      if pa > 0 then
        if kind ~= "SOLID" or type(p.color) ~= "table" then
          unresolved = true
        else
          local eff = clamp01(pa * (p.color.a ~= nil and p.color.a or 1))
          if eff >= 1 then
            coat_c = { r = clamp01(p.color.r), g = clamp01(p.color.g), b = clamp01(p.color.b), a = 1 }
            coat_a, unresolved = 1, false
          elseif eff > 0 then
            local na = eff + coat_a * (1 - eff)
            coat_c, coat_a = composite_over(p.color, coat_c, eff / na), na
          end
        end
      end
    end
  end
  if unresolved then return nil end
  return { color = coat_c, alpha = coat_a }
end

local function coat_under(coats, fills, node_opacity)
  local flat = flatten_fills(fills)
  if flat == nil then return nil, true end
  local alpha = clamp01(flat.alpha * clamp01(node_opacity))
  if alpha <= 0 then return nil, false end
  if alpha < 1 then ins(coats, { color = flat.color, alpha = alpha }); return nil, false end
  local bg = flat.color
  for i = #coats, 1, -1 do bg = composite_over(coats[i].color, bg, coats[i].alpha) end
  return bg, true
end

local function box_covers(outer_b, inner_b)
  if type(outer_b) ~= "table" or type(inner_b) ~= "table" then return false end
  local ox, oy, ow, oh = tonumber(outer_b.x) or 0, tonumber(outer_b.y) or 0, tonumber(outer_b.width) or 0, tonumber(outer_b.height) or 0
  local ix, iy, iw, ih = tonumber(inner_b.x) or 0, tonumber(inner_b.y) or 0, tonumber(inner_b.width) or 0, tonumber(inner_b.height) or 0
  return ow > 0 and oh > 0 and iw > 0 and ih > 0
    and ox <= ix + 1e-4 and oy <= iy + 1e-4 and (ox + ow) >= (ix + iw - 1e-4) and (oy + oh) >= (iy + ih - 1e-4)
end

local function resolve_text_backdrop(detail, ancestor_stack, siblings_by_depth)
  if type(detail) ~= "table" then return nil end
  local coats, cur_bounds = {}, detail.bounds
  for i = #ancestor_stack, 1, -1 do
    local anc = ancestor_stack[i]
    local sib_list = siblings_by_depth[anc.depth + 1]
    if type(sib_list) == "table" and cur_bounds ~= nil then
      for j = #sib_list, 1, -1 do
        local sib = sib_list[j]
        local sd = sib.detail
        if sd ~= nil and sd.visible ~= false and (sd.opacity or 1) > 0 and sib.kind ~= "TEXT"
          and BOX_TYPES[sib.kind] and (sib.child_count or 0) == 0 and box_covers(sd.bounds, cur_bounds)
        then
          local resolved, done = coat_under(coats, sd.fills, sd.opacity or 1)
          if done then return resolved end
        end
      end
    end
    if anc.detail ~= nil then
      local res, done = coat_under(coats, anc.detail.fills, anc.detail.opacity or 1)
      if done then return res end
      if cur_bounds ~= nil and type(anc.detail.bounds) == "table" then
        cur_bounds = { x = (cur_bounds.x or 0) + (anc.detail.bounds.x or 0), y = (cur_bounds.y or 0) + (anc.detail.bounds.y or 0), width = cur_bounds.width or 0, height = cur_bounds.height or 0 }
      end
    end
  end
  return nil
end

local function text_foreground_over(detail, bg)
  if type(detail.fills) ~= "table" then return nil end
  local active, base_idx, has_visible = {}, 1, false
  for idx, p in ipairs(detail.fills) do
    if type(p) == "table" and p.visible ~= false and string.upper(tostring(p.kind or "SOLID")) == "SOLID"
      and type(p.color) == "table" and clamp01(p.opacity ~= nil and p.opacity or 1) >= 1 and (p.color.a == nil or p.color.a >= 1)
    then base_idx = idx end
  end
  for idx = base_idx, #detail.fills do
    local p = detail.fills[idx]
    if type(p) == "table" and p.visible ~= false then
      local pa = clamp01(p.opacity ~= nil and p.opacity or 1)
      if pa > 0 then
        if string.upper(tostring(p.kind or "SOLID")) ~= "SOLID" or type(p.color) ~= "table" then return nil end
        local eff = clamp01(pa * (p.color.a ~= nil and p.color.a or 1))
        if eff > 0 then ins(active, { color = p.color, alpha = eff }); has_visible = true end
      end
    end
  end
  if not has_visible then return nil end
  local fg = bg
  for _, item in ipairs(active) do fg = composite_over(item.color, fg, item.alpha) end
  return fg
end

local function is_bold_style(style_name)
  local s = string.lower(tostring(style_name or ""))
  for _, kw in ipairs({ "bold", "black", "heavy", "700", "800", "900" }) do
    if string.find(s, kw, 1, true) ~= nil then return true end
  end
  return false
end

local function check_color_contrast(ctx, node_id, node_name, detail, ancestor_stack, sibling_history, wcag_level)
  if detail.visible == false or (detail.opacity or 1) <= 0 then return end
  local bg = resolve_text_backdrop(detail, ancestor_stack, sibling_history)
  if bg == nil then return end
  local fg = text_foreground_over(detail, bg)
  if fg == nil then return end
  local ratio = wcag_contrast_ratio(fg, bg)
  local ti = type(detail.text) == "table" and detail.text or {}
  local fs = tonumber(ti.font_size) or 14
  local large = fs >= 24 or (fs >= 18.66 and is_bold_style(ti.font_style))
  local min_aa, min_aaa = large and 3.0 or 4.5, large and 4.5 or 7.0
  local min_ratio = wcag_level == "AAA" and min_aaa or min_aa
  if ratio < min_ratio then
    emit(ctx, "color-contrast", node_id, node_name,
      fmt("Contrast ratio %.2f:1 is below WCAG %s (%.1f:1)", ratio, wcag_level, min_ratio), {
        ratio = math.floor(ratio * 100) / 100, min_ratio = min_ratio,
        wcag_level = wcag_level, aa_pass = ratio >= min_aa, aaa_pass = ratio >= min_aaa,
      })
  end
end

local function has_interactive_ancestor(ancestor_stack)
  for i = #ancestor_stack, 1, -1 do
    local anc = ancestor_stack[i]
    if is_interactive_name(anc.name) and not is_plural_only_control_group(anc.name, anc.child_count) then return true end
  end
  return false
end

local function inspect_page(page_idx, page_name, nodes, detail_by_id, fill_bound, text_bound, effect_bound, active_rules, opts, issues, fix_ops)
  local ctx = { issues = issues, page_idx = page_idx, page_name = page_name }
  if active_rules["empty-page"] and (#nodes == 0 or (#nodes == 1 and (nodes[1].child_count or 0) == 0)) then
    emit(ctx, "empty-page", nodes[1] and nodes[1].id or nil, nodes[1] and nodes[1].name or page_name, "Page has no child layers")
  end

  local siblings_by_depth, sibling_history, ancestor_stack = {}, {}, {}
  local max_seen_depth, duplicate_counts = -1, {}

  for _, node in ipairs(nodes) do
    local depth = node.depth or 0
    local node_id, node_name = node.id or "", node.name or ""
    local kind = string.upper(tostring(node.kind or "LAYER"))
    local child_count = node.child_count or 0
    local detail = detail_by_id[node_id]

    for d = depth + 1, max_seen_depth do siblings_by_depth[d] = nil; sibling_history[d] = nil end
    while #ancestor_stack > 0 and ancestor_stack[#ancestor_stack].depth >= depth do table.remove(ancestor_stack) end
    max_seen_depth = depth

    if active_rules["excessive-depth"] and depth > opts.max_depth then
      emit(ctx, "excessive-depth", node_id, node_name,
        fmt("Layer depth %d exceeds max_depth %d", depth, opts.max_depth), { depth = depth, max_depth = opts.max_depth })
    end

    if is_blank(node_name) then
      if active_rules["unnamed-layer"] then
        emit(ctx, "unnamed-layer", node_id, node_name, "Layer has an empty or whitespace-only name", { depth = depth })
        if node_id ~= "" then ins(fix_ops, { op = "rename_node", node_id = node_id, name = fmt("%s-%s", kind, node_id) }) end
      end
    else
      local level = siblings_by_depth[depth]
      if level == nil then level = {}; siblings_by_depth[depth] = level end
      if level[node_name] then
        if active_rules["duplicate-sibling-name"] then
          duplicate_counts[node_name] = (duplicate_counts[node_name] or 1) + 1
          emit(ctx, "duplicate-sibling-name", node_id, node_name,
            fmt("Duplicate sibling layer name %q at depth %d", node_name, depth), { depth = depth })
          if node_id ~= "" then
            ins(fix_ops, { op = "rename_node", node_id = node_id, name = fmt("%s (%d)", node_name, duplicate_counts[node_name]) })
          end
        end
      else
        level[node_name] = true
      end
    end

    if active_rules["no-groups"] and kind == "GROUP" then
      emit(ctx, "no-groups", node_id, node_name, "Group should be converted to Frame for auto-layout support")
    end

    if detail ~= nil and kind ~= "CANVAS" then
      if active_rules["no-hidden-layers"] and detail.visible == false then
        emit(ctx, "no-hidden-layers", node_id, node_name, "Hidden layer detected")
      end

      if active_rules["zero-opacity-visible"] and detail.visible == true and tonumber(detail.opacity) ~= nil and tonumber(detail.opacity) <= 0 then
        emit(ctx, "zero-opacity-visible", node_id, node_name, "Visible layer has zero opacity")
        if node_id ~= "" then ins(fix_ops, { op = "set_visible", node_id = node_id, visible = false }) end
      end

      if active_rules["non-integer-bounds"] and type(detail.bounds) == "table" then
        local b, bad, fix_op = detail.bounds, {}, { op = "set_bounds", node_id = node_id }
        if is_non_integer(b.x) then ins(bad, "x"); fix_op.x = round_int(b.x) end
        if is_non_integer(b.y) then ins(bad, "y"); fix_op.y = round_int(b.y) end
        if is_non_integer(b.width) then ins(bad, "width"); fix_op.width = math.max(0, round_int(b.width)) end
        if is_non_integer(b.height) then ins(bad, "height"); fix_op.height = math.max(0, round_int(b.height)) end
        if #bad > 0 then
          emit(ctx, "non-integer-bounds", node_id, node_name, fmt(
            "Layer bounds have non-integer %s (%.2f, %.2f, %.2fx%.2f)",
            table.concat(bad, "/"), tonumber(b.x) or 0, tonumber(b.y) or 0, tonumber(b.width) or 0, tonumber(b.height) or 0))
          if node_id ~= "" then ins(fix_ops, fix_op) end
        end
      end

      if active_rules["unbound-solid-fill"] and detail.visible ~= false and has_visible_solid_fill(detail)
        and not fill_bound[node_id] and #(detail.bound_variables or {}) == 0
      then
        emit(ctx, "unbound-solid-fill", node_id, node_name, "Visible solid fill is not bound to a color variable")
      end

      if active_rules["color-contrast"] and kind == "TEXT" then
        check_color_contrast(ctx, node_id, node_name, detail, ancestor_stack, sibling_history, opts.wcag_level)
      end

      if active_rules["min-text-size"] and kind == "TEXT" and detail.visible ~= false and type(detail.text) == "table" then
        local fs = tonumber(detail.text.font_size)
        if fs ~= nil and fs < opts.min_text_size then
          emit(ctx, "min-text-size", node_id, node_name, fmt("Text size %spx is below minimum %spx", tostring(fs), tostring(opts.min_text_size)))
        end
      end

      if active_rules["touch-target-size"] and TOUCH_KINDS[kind] and type(detail.bounds) == "table"
        and is_interactive_name(node_name) and not is_plural_only_control_group(node_name, child_count) and not has_interactive_ancestor(ancestor_stack)
      then
        local w, h = tonumber(detail.bounds.width) or 0, tonumber(detail.bounds.height) or 0
        if w < opts.min_touch_size or h < opts.min_touch_size then
          emit(ctx, "touch-target-size", node_id, node_name, fmt("Touch target %.0fx%.0fpx is smaller than %dpx minimum", w, h, opts.min_touch_size))
        end
      end

      if active_rules["consistent-spacing"] and (kind == "FRAME" or kind == "COMPONENT" or kind == "SYMBOL")
        and type(detail.layout) == "table" and detail.layout.mode ~= "NONE"
      then
        for _, pair in ipairs({
          { "gap", tonumber(detail.layout.item_spacing) or 0 },
          { "padding_top", tonumber(detail.layout.padding_top) or 0 },
          { "padding_right", tonumber(detail.layout.padding_right) or 0 },
          { "padding_bottom", tonumber(detail.layout.padding_bottom) or 0 },
          { "padding_left", tonumber(detail.layout.padding_left) or 0 },
        }) do
          if pair[2] > 0 and not SPACING_SCALE[pair[2]] and not is_multiple_of(pair[2], 4, 0.01) then
            emit(ctx, "consistent-spacing", node_id, node_name, fmt("%s %.2gpx is not on the spacing scale or 4px grid", pair[1], pair[2]))
          end
        end
      end

      if active_rules["consistent-radius"] and RADIUS_KINDS[kind] and detail.corner_radius ~= nil then
        local r = tonumber(detail.corner_radius) or 0
        if r > 0 and r ~= PILL_RADIUS and not RADIUS_SCALE[r] then
          emit(ctx, "consistent-radius", node_id, node_name, fmt("Corner radius %.2gpx is not in standard radius scale", r))
        end
      end

      if active_rules["no-empty-frames"] and kind == "FRAME" and child_count == 0 then
        local b = type(detail.bounds) == "table" and detail.bounds or {}
        local is_spacer = string.find(string.lower(node_name), "spacer", 1, true) ~= nil
          or (tonumber(b.width) or 0) <= 1 or (tonumber(b.height) or 0) <= 1
        if not is_spacer and not has_visible_solid_fill(detail) then
          emit(ctx, "no-empty-frames", node_id, node_name, "Empty frame with no fill")
        end
      end

      if active_rules["prefer-auto-layout"] and (kind == "FRAME" or kind == "COMPONENT" or kind == "SYMBOL")
        and child_count >= 2 and (detail.layout == nil or detail.layout.mode == "NONE")
      then
        emit(ctx, "prefer-auto-layout", node_id, node_name, fmt("Frame with %d children does not use auto layout", child_count))
      end

      if active_rules["text-style-required"] and kind == "TEXT" and detail.visible ~= false
        and type(detail.text) == "table" and #(detail.text.characters or "") > 2
        and not text_bound[node_id] and #(detail.bound_variables or {}) == 0
      then
        emit(ctx, "text-style-required", node_id, node_name, "Text layer has no typography variable bindings")
      end

      if active_rules["effect-style-required"] and (detail.effect_count or 0) > 0 and not effect_bound[node_id] then
        emit(ctx, "effect-style-required", node_id, node_name, fmt("Layer has %d effect(s) without a shared effect binding", detail.effect_count))
      end

      if active_rules["no-detached-instances"] and kind == "FRAME" and child_count > 0
        and detail.layout ~= nil and detail.layout.mode ~= "NONE" and looks_like_component_name(node_name)
      then
        emit(ctx, "no-detached-instances", node_id, node_name, fmt('Frame "%s" looks like a component but is not an instance', node_name))
      end
    end

    if sibling_history[depth] == nil then sibling_history[depth] = {} end
    local rec = { id = node_id, name = node_name, kind = kind, depth = depth, child_count = child_count, detail = detail }
    ins(sibling_history[depth], rec)
    if child_count > 0 then ins(ancestor_stack, rec) end
  end
end

local function check_single_page(file, page_idx, active_rules, needs_details, needs_bindings, opts, issues, fix_ops)
  local tree = openpencil.tree(file, page_idx, nil)
  local detail_by_id = {}
  if needs_details then
    for _, d in ipairs(unwrap_details(openpencil.page_details(file, page_idx, nil))) do
      if type(d.id) == "string" then detail_by_id[d.id] = d end
    end
  end
  local fill_bound, text_bound, effect_bound = {}, {}, {}
  if needs_bindings then
    fill_bound, text_bound, effect_bound = index_bindings(openpencil.bindings(file, page_idx))
  end
  inspect_page(tree.page_index or page_idx, tree.page_name or "", tree.nodes or {}, detail_by_id, fill_bound, text_bound, effect_bound, active_rules, opts, issues, fix_ops)
end

local function run_check(input)
  local params = input or {}
  local max_depth = params.max_depth ~= nil and parse_non_negative_int(params.max_depth, "max_depth") or DEFAULT_MAX_DEPTH

  if params.list_rules == true then
    return {
      file = type(params.file) == "string" and params.file or "",
      max_depth = max_depth, pages_checked = 0, issue_count = 0, issues = {},
      rules = RULE_CATALOG, presets = PRESET_LISTS,
    }
  end

  local file = params.file
  if type(file) ~= "string" or is_blank(file) then error("missing required parameter: file") end

  local active_rules, preset_name = resolve_active_rules(params)
  local wcag_level = string.upper(tostring(params.wcag_level or "AA"))
  if wcag_level ~= "AA" and wcag_level ~= "AAA" then wcag_level = "AA" end

  local default_touch = (preset_name == "strict" or preset_name == "a11y") and DEFAULT_AAA_TOUCH_SIZE or DEFAULT_AA_TOUCH_SIZE
  local opts = {
    max_depth = max_depth, wcag_level = wcag_level,
    min_touch_size = params.min_touch_size ~= nil and parse_non_negative_int(params.min_touch_size, "min_touch_size") or default_touch,
    min_text_size = params.min_text_size ~= nil and parse_non_negative_int(params.min_text_size, "min_text_size") or DEFAULT_MIN_TEXT_SIZE,
  }

  local need_d = false
  for r in pairs(active_rules) do
    if r ~= "empty-page" and r ~= "excessive-depth" and r ~= "unnamed-layer" and r ~= "duplicate-sibling-name" and r ~= "no-groups" then
      need_d = true; break
    end
  end
  local needs_details = need_d
  local needs_bindings = active_rules["unbound-solid-fill"] == true
    or active_rules["text-style-required"] == true or active_rules["effect-style-required"] == true

  local target_page = params.page ~= nil and parse_non_negative_int(params.page, "page") or nil
  local info = openpencil.info(file)
  local issues, fix_ops, pages_checked = {}, {}, 0

  if target_page ~= nil then
    pages_checked = 1
    check_single_page(file, target_page, active_rules, needs_details, needs_bindings, opts, issues, fix_ops)
  else
    for _, page_summary in ipairs(info.pages or {}) do
      pages_checked = pages_checked + 1
      check_single_page(file, page_summary.index or 0, active_rules, needs_details, needs_bindings, opts, issues, fix_ops)
    end
  end

  return {
    file = file, preset = preset_name, max_depth = max_depth,
    pages_checked = pages_checked, issue_count = #issues, issues = issues, fix_ops = fix_ops,
  }
end

local function render_audit_prompt(args)
  local file = args and args.file or "design.fig"
  local report = run_check({ file = file, max_depth = args and args.max_depth or DEFAULT_MAX_DEPTH, preset = args and args.preset or nil })
  return fmt(
    "Review the %d design lint issue(s) found in `%s` (%d page(s) checked). Propose safe `openpencil patch` fixes for any flagged layers.",
    report.issue_count or 0, file, report.pages_checked or 0
  )
end

return {
  name = "lint",
  version = "0.5.0",
  description = "Inspect .fig pages and layers across 19 accessibility, layout, token, and structural lint rules",
  capabilities = { "doc:read" },
  hooks = { lint_rules = ALL_RULE_IDS, prompts = { "audit_layers" } },
  commands = {
    check = { description = "Run design lint rules on one or all pages of a .fig document, or list available rules", run = run_check },
  },
  prompts = {
    audit_layers = {
      description = "Run design lint checks and ask an agent to plan structural fixes",
      arguments = {
        { name = "file", description = "Path to the .fig document within workspace root", required = true },
        { name = "max_depth", description = "Maximum allowed layer depth", required = false },
        { name = "preset", description = "Rule preset (minimal, recommended, strict, a11y, design-system)", required = false },
      },
      render = render_audit_prompt,
    },
  },
  tools = {
    check = {
      description = "Inspect a .fig document using lint presets or rules",
      input_schema = {
        type = "object",
        properties = {
          file = { type = "string", description = "Path to .fig file (optional with list_rules)" },
          page = { type = "integer", minimum = 0, description = "Optional 0-based page index" },
          max_depth = { type = "integer", minimum = 0, description = "Max layer depth (default 8)" },
          preset = { type = "string", enum = { "minimal", "recommended", "strict", "a11y", "design-system" }, default = "recommended", description = "Lint preset" },
          rule = { type = "string", description = "Rule ID or comma-separated IDs" },
          wcag_level = { type = "string", enum = { "AA", "AAA" }, default = "AA", description = "WCAG level for color-contrast" },
          list_rules = { type = "boolean", description = "Return rule catalog and presets" },
        },
      },
      run = run_check,
    },
  },
}
