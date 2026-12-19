local config = dofile(vim.env.DIR .. "/symlinks/vim/lua/lazy-config.lua")
local specs, lazy_opts = config.plugins, config.options

local installed
package.preload["nvim-treesitter"] = function()
  return {
    install = function(parsers)
      installed = parsers
      return {
        wait = function()
          error("Parser installation must not block the editor")
        end,
      }
    end,
  }
end

assert(lazy_opts and lazy_opts.defaults and lazy_opts.defaults.lazy == true,
  "lazy.nvim should default to lazy-loading plugins")
local specs_by_name = {}
for _, spec in ipairs(specs) do
  specs_by_name[spec[1]] = spec
end
for _, removed in ipairs({
  "nanotech/jellybeans.vim",
  "morhetz/gruvbox",
  "neovimhaskell/haskell-vim",
  "pangloss/vim-javascript",
  "rust-lang/rust.vim",
}) do
  assert(specs_by_name[removed] == nil, "Unused plugin should stay removed: " .. removed)
end
for _, eager in ipairs({
  "folke/tokyonight.nvim",
  "nvim-lualine/lualine.nvim",
  "nvim-treesitter/nvim-treesitter",
}) do
  assert(specs_by_name[eager] and specs_by_name[eager].lazy == false,
    "Startup plugin must opt into eager loading: " .. eager)
end
assert(specs_by_name["nvim-tree/nvim-tree.lua"].cmd ~= nil, "nvim-tree should lazy-load on commands")
assert(specs_by_name["tpope/vim-fugitive"].cmd ~= nil, "vim-fugitive should lazy-load on commands")
assert(specs_by_name["junegunn/fzf.vim"].cmd ~= nil, "fzf.vim should lazy-load on commands")
assert(specs_by_name["junegunn/fzf.vim"].dependencies ~= nil, "fzf.vim must declare junegunn/fzf dependency")

local fzf = specs_by_name["junegunn/fzf.vim"]
vim.env.FZF_DEFAULT_COMMAND = "custom-search"
fzf.init()
assert(vim.env.FZF_DEFAULT_COMMAND == "custom-search", "FZF must preserve the shell's search command")
for _, key in ipairs(fzf.keys) do
  local command = key[2]:match("^<cmd>(%a+)<cr>$")
  assert(vim.startswith(command, vim.g.fzf_command_prefix) and vim.tbl_contains(fzf.cmd, command),
    "FZF mappings must invoke registered prefixed commands")
end

local tmux_nav = specs_by_name["christoomey/vim-tmux-navigator"]
assert(tmux_nav and tmux_nav.keys and #tmux_nav.keys == 5, "vim-tmux-navigator must define 5 lazy keys")
for _, key in ipairs(tmux_nav.keys) do
  assert(type(key[2]) == "string" and key[2]:match("^<cmd>TmuxNavigate%a+<cr>$"),
    "vim-tmux-navigator <cmd> mapping must not embed <C-U>: " .. tostring(key[2]))
end

local easy_align = specs_by_name["junegunn/vim-easy-align"]
assert(easy_align and easy_align.keys, "vim-easy-align must define lazy keys")
local saw_enter_visual = false
for _, key in ipairs(easy_align.keys) do
  if key[1] == "<Enter>" then
    assert(key.mode == "x", "EasyAlign <Enter> must bind visual mode (x), not select mode (v)")
    saw_enter_visual = true
  end
end
assert(saw_enter_visual, "EasyAlign must map <Enter> in visual mode")

local treesitter = specs_by_name["nvim-treesitter/nvim-treesitter"]
assert(treesitter, "Tree-sitter plugin must be configured")
assert(treesitter.build == ":TSUpdate", "Plugin updates must update installed parsers")
treesitter.config()
assert(installed == nil, "Startup must not install parsers")
vim.cmd("TSInstallConfigured")
assert(installed and #installed == 23, "Explicit setup must install the configured parsers")
assert(vim.tbl_contains(installed, "rust"), "Configured parsers must include Rust")
assert(vim.tbl_contains(installed, "markdown_inline"), "Configured parsers must include Markdown injections")
for _, parser in ipairs({ "qmljs", "powershell", "dockerfile", "diff", "gitcommit" }) do
  assert(vim.tbl_contains(installed, parser), "Configured parsers must include " .. parser)
end

local ts_patterns = {}
for _, autocmd in ipairs(vim.api.nvim_get_autocmds({ group = "TreesitterConfig", event = "FileType" })) do
  ts_patterns[autocmd.pattern] = true
end
assert(ts_patterns["help"], "Tree-sitter FileType autocmd must match Neovim's help filetype")
for _, ft in ipairs({ "bash", "jsonc", "qml", "qmljs", "ps1", "dockerfile", "diff", "gitcommit" }) do
  assert(ts_patterns[ft], "Tree-sitter FileType autocmd must match " .. ft)
end
assert(vim.treesitter.language.get_lang("jsonc") == "json",
  "jsonc filetype must resolve to json parser")

-- Verify Tree-sitter falls back silently when parsers/queries are missing or fail.
local notifications = {}
local start_calls = {}
local saved_notify = vim.notify
local saved_ts_add = vim.treesitter.language.add
local saved_ts_query_get = vim.treesitter.query.get
local saved_ts_start = vim.treesitter.start

local ts_ok, ts_err = pcall(function()
  vim.notify = function(msg, level)
    notifications[#notifications + 1] = { msg = msg, level = level }
  end

  local function open_ft(ft, indentexpr)
    vim.cmd("enew")
    local buf = vim.api.nvim_get_current_buf()
    vim.bo[buf].indentexpr = indentexpr or ""
    vim.bo[buf].filetype = ft
    return buf
  end

  -- Missing parser must skip silently without notifying or changing indentexpr.
  vim.treesitter.language.add = function(lang)
    return nil, 'No parser for language "' .. lang .. '"'
  end
  vim.treesitter.query.get = function()
    error("query.get must not run when parser is unavailable")
  end
  vim.treesitter.start = function(buf, lang)
    start_calls[#start_calls + 1] = { buf = buf, lang = lang }
  end
  local ps1_missing = open_ft("ps1", "ExistingIndent()")
  assert(#notifications == 0, "Missing parser must not emit notifications")
  assert(#start_calls == 0, "Missing parser must not call vim.treesitter.start")
  assert(vim.bo[ps1_missing].indentexpr == "ExistingIndent()",
    "Missing parser must preserve existing indentexpr")

  -- Missing highlights query must not start highlighting or override indentexpr.
  vim.treesitter.language.add = function() return true end
  vim.treesitter.query.get = function(_, query_name)
    return query_name == "indents" and {} or nil
  end
  local no_hl_buf = open_ft("dockerfile", "ExistingIndent()")
  assert(#notifications == 0, "Missing highlights query must not notify")
  assert(#start_calls == 0, "Missing highlights query must not start Tree-sitter")
  assert(vim.bo[no_hl_buf].indentexpr == "ExistingIndent()",
    "Missing highlights query must preserve indentexpr")

  -- Start error must skip silently without notifying or overriding indentexpr.
  vim.treesitter.query.get = function() return {} end
  vim.treesitter.start = function() error("fixture parser start error") end
  local err_buf = open_ft("ps1", "ExistingIndent()")
  assert(#notifications == 0, "Failed vim.treesitter.start must not emit notifications")
  assert(vim.bo[err_buf].indentexpr == "ExistingIndent()",
    "Failed vim.treesitter.start must preserve indentexpr")

  -- Available parser + highlights without indents must start highlighting but keep indentexpr.
  vim.treesitter.query.get = function(_, query_name)
    return query_name == "highlights" and {} or nil
  end
  vim.treesitter.start = function(buf, lang)
    start_calls[#start_calls + 1] = { buf = buf, lang = lang }
  end
  local dockerfile_buf = open_ft("dockerfile", "ExistingIndent()")
  assert(#notifications == 0, "Successful start must not emit notifications")
  assert(#start_calls == 1 and start_calls[1].buf == dockerfile_buf and start_calls[1].lang == "dockerfile",
    "Available parser must start Tree-sitter with resolved language")
  assert(vim.bo[dockerfile_buf].indentexpr == "ExistingIndent()",
    "Language without indents query must preserve existing indentexpr")

  -- Available parser + highlights + indents must enable both highlighting and indentexpr.
  vim.treesitter.query.get = function() return {} end
  local ps1_ready = open_ft("ps1", "ExistingIndent()")
  assert(#notifications == 0, "Successful start with indents must not emit notifications")
  assert(#start_calls == 2 and start_calls[2].buf == ps1_ready and start_calls[2].lang == "powershell",
    "ps1 filetype must resolve to powershell parser")
  assert(vim.bo[ps1_ready].indentexpr == "v:lua.require'nvim-treesitter'.indentexpr()",
    "Language with indents query must enable Tree-sitter indentexpr")
end)
vim.notify = saved_notify
vim.treesitter.language.add = saved_ts_add
vim.treesitter.query.get = saved_ts_query_get
vim.treesitter.start = saved_ts_start
assert(ts_ok, "Tree-sitter fallback checks failed: " .. tostring(ts_err))

-- Exercise native Neovim 0.11+ LSP setup without launching external servers.
if vim.fn.has("nvim-0.11") == 1 then
  local lsp = dofile(vim.env.DIR .. "/symlinks/vim/lua/lsp.lua")
  local configured = {}
  local enabled = {}
  local saved_config = vim.lsp.config
  local saved_enable = vim.lsp.enable
  local saved_executable = vim.fn.executable
  local saved_diag_config = vim.diagnostic.config
  local diag_opts

  vim.lsp.config = function(name, cfg) configured[name] = cfg end
  vim.lsp.enable = function(name) enabled[name] = true end
  vim.fn.executable = function(cmd)
    return (cmd == "rust-analyzer" or cmd == "ruff" or cmd == "taplo") and 1 or 0
  end
  vim.diagnostic.config = function(opts) diag_opts = opts end

  local ok, err = pcall(lsp.setup)
  vim.lsp.config = saved_config
  vim.lsp.enable = saved_enable
  vim.fn.executable = saved_executable
  vim.diagnostic.config = saved_diag_config
  assert(ok, "lsp.setup() failed: " .. tostring(err))

  for _, server in ipairs({
    "rust_analyzer",
    "gopls",
    "lua_ls",
    "ruff",
    "basedpyright",
    "qmlls",
    "bashls",
    "taplo",
    "jsonls",
    "yamlls",
    "ts_ls",
  }) do
    assert(configured[server] ~= nil, "Missing LSP server config: " .. server)
  end
  assert(configured.rust_analyzer.settings["rust-analyzer"].check.command == "clippy",
    "rust-analyzer must use clippy")
  assert(configured.yamlls.settings.redhat.telemetry.enabled == false,
    "yamlls must disable telemetry")
  assert(enabled.rust_analyzer and enabled.ruff and enabled.taplo,
    "Available LSP executables must be enabled")
  for _, absent in ipairs({
    "gopls",
    "lua_ls",
    "basedpyright",
    "qmlls",
    "bashls",
    "jsonls",
    "yamlls",
    "ts_ls",
  }) do
    assert(not enabled[absent], "Missing LSP executable must not be enabled: " .. absent)
  end
  assert(diag_opts and diag_opts.severity_sort == true, "Diagnostics must sort by severity")
  assert(diag_opts.signs.text[vim.diagnostic.severity.ERROR] == "E", "Diagnostic signs must use ASCII")

  local lsp_autocmds = vim.api.nvim_get_autocmds({ group = "DotfilesLsp", event = "LspAttach" })
  assert(#lsp_autocmds == 1, "LspAttach autocmd must be registered once")
  vim.g.mapleader = ","

  -- Attach a client supporting completion and inlay hints on a fresh buffer.
  vim.cmd("enew")
  local buf = vim.api.nvim_get_current_buf()
  local completion_calls = {}
  local inlay_state = false
  local saved_get_client = vim.lsp.get_client_by_id
  local saved_completion = vim.lsp.completion
  local saved_inlay = vim.lsp.inlay_hint
  local full_client = {
    id = 42,
    supports_method = function(_, method)
      return method == "textDocument/completion" or method == "textDocument/inlayHint"
    end,
  }
  local minimal_client = {
    id = 43,
    supports_method = function() return false end,
  }
  vim.lsp.get_client_by_id = function(id)
    if id == 42 then return full_client end
    if id == 43 then return minimal_client end
    return nil
  end
  vim.lsp.completion = {
    enable = function(enable, client_id, bufnr, opts)
      completion_calls[#completion_calls + 1] = { enable, client_id, bufnr, opts }
    end,
    get = function() end,
  }
  vim.lsp.inlay_hint = {
    is_enabled = function() return inlay_state end,
    enable = function(enable) inlay_state = enable end,
  }

  local attach_ok, attach_err = pcall(function()
    lsp_autocmds[1].callback({ buf = buf, data = { client_id = 42 } })
    for _, lhs in ipairs({ "gd", ",lf", ",d", ",q", ",lh" }) do
      local map = vim.fn.maparg(lhs, "n", false, true)
      assert(map.buffer == 1 and type(map.callback) == "function",
        "LspAttach must bind " .. lhs)
    end
    local cspace = vim.fn.maparg("<C-Space>", "i", false, true)
    assert(cspace.buffer == 1 and type(cspace.callback) == "function",
      "LspAttach must bind <C-Space> when completion is supported")
    assert(#completion_calls == 1
      and completion_calls[1][1] == true
      and completion_calls[1][2] == 42
      and completion_calls[1][3] == buf
      and completion_calls[1][4].autotrigger == true,
      "LspAttach must enable native LSP completion with autotrigger")

    local lh_map = vim.fn.maparg(",lh", "n", false, true)
    lh_map.callback()
    assert(inlay_state == true, ",lh must enable inlay hints")
    lh_map.callback()
    assert(inlay_state == false, ",lh must toggle inlay hints off")

    -- A client without completion or inlayHint support must not bind optional mappings.
    vim.cmd("enew")
    local minimal_buf = vim.api.nvim_get_current_buf()
    lsp_autocmds[1].callback({ buf = minimal_buf, data = { client_id = 43 } })
    assert(#completion_calls == 1, "Unsupported client must not enable completion")
    assert(vim.fn.maparg(",lh", "n", false, true).buffer == nil,
      "Unsupported client must not bind ,lh")
    assert(vim.fn.maparg("<C-Space>", "i", false, true).buffer == nil,
      "Unsupported client must not bind <C-Space>")
  end)
  vim.lsp.get_client_by_id = saved_get_client
  vim.lsp.completion = saved_completion
  vim.lsp.inlay_hint = saved_inlay
  assert(attach_ok, "LspAttach checks failed: " .. tostring(attach_err))
end

local ibl_spec
for _, spec in ipairs(specs) do
  if spec[1] == "lukas-reineke/indent-blankline.nvim" then
    ibl_spec = spec
    break
  end
end
assert(ibl_spec, "indent-blankline.nvim must be configured")
local ibl_options
package.loaded.ibl = {
  setup = function(opts) ibl_options = opts end,
}
ibl_spec.config()
assert(ibl_options and ibl_options.exclude and ibl_options.exclude.filetypes, "ibl must configure excluded filetypes")
assert(vim.tbl_contains(ibl_options.exclude.filetypes, "NvimTree"), "ibl must exclude NvimTree")
assert(vim.tbl_contains(ibl_options.exclude.filetypes, "help"), "ibl must exclude help")
assert(vim.tbl_contains(ibl_options.exclude.filetypes, "lazy"), "ibl must exclude lazy")
assert(not vim.tbl_contains(ibl_options.exclude.filetypes, "neo-tree"), "ibl should not list unused neo-tree")

-- Exercise the actual buffer mappings without installing plugins or touching Git.
local gitsigns
for _, spec in ipairs(specs) do
  if spec[1] == "lewis6991/gitsigns.nvim" then
    gitsigns = spec
    break
  end
end
assert(gitsigns, "Gitsigns must be configured")
local options
local calls = {}
local function action(name)
  return function(...) calls[#calls + 1] = { name, ... } end
end
package.loaded.gitsigns = {
  setup = function(opts) options = opts end,
  nav_hunk = action("navigate"),
  stage_hunk = action("stage"),
  reset_hunk = action("reset"),
  stage_buffer = action("stage_buffer"),
  reset_buffer = action("reset_buffer"),
  preview_hunk = action("preview"),
  preview_hunk_inline = action("inline"),
  blame_line = action("blame"),
  toggle_current_line_blame = action("toggle_blame"),
  diffthis = action("diff"),
}
gitsigns.config()
vim.g.mapleader = ","
options.on_attach(vim.api.nvim_get_current_buf())
local function mapping(lhs)
  local map = vim.fn.maparg(lhs, "n", false, true)
  assert(map.buffer == 1 and type(map.callback) == "function", "Missing buffer mapping: " .. lhs)
  return map.callback
end
for _, case in ipairs({ { "]c", "next" }, { "[c", "prev" } }) do
  local callback = mapping(case[1])
  assert(callback() == "<Ignore>")
  assert(vim.wait(1000, function() return #calls > 0 end), "Navigation was not scheduled")
  assert(vim.deep_equal(table.remove(calls), { "navigate", case[2] }))
  vim.wo.diff = true
  assert(callback() == case[1], "Diff windows must retain native navigation")
  vim.wait(20, function() return #calls > 0 end)
  assert(#calls == 0, "Diff navigation must not invoke Gitsigns")
  vim.wo.diff = false
end
mapping(",hu")()
assert(vim.deep_equal(table.remove(calls), { "stage" }))
mapping(",hB")()
assert(vim.deep_equal(table.remove(calls), { "toggle_blame" }))
mapping(",hi")()
assert(vim.deep_equal(table.remove(calls), { "inline" }))
assert(vim.fn.maparg(",tb", "n") == "" and vim.fn.maparg(",td", "n") == "",
  "Gitsigns must not collide with the <leader>t terminal mapping")
for _, lhs in ipairs({ ",hs", ",hr" }) do
  local xmap = vim.fn.maparg(lhs, "x", false, true)
  local smap = vim.fn.maparg(lhs, "s", false, true)
  assert(xmap.buffer == 1 and type(xmap.callback) == "function", "Missing visual mapping: " .. lhs)
  assert(smap.buffer == nil, "Gitsigns mapping must not bind select mode: " .. lhs)
end
print("Gitsigns mappings passed")
