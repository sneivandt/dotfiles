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
for _, ft in ipairs({ "qml", "qmljs", "ps1", "dockerfile", "diff", "gitcommit" }) do
  assert(ts_patterns[ft], "Tree-sitter FileType autocmd must match " .. ft)
end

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
    return (cmd == "rust-analyzer" or cmd == "ruff") and 1 or 0
  end
  vim.diagnostic.config = function(opts) diag_opts = opts end

  local ok, err = pcall(lsp.setup)
  vim.lsp.config = saved_config
  vim.lsp.enable = saved_enable
  vim.fn.executable = saved_executable
  vim.diagnostic.config = saved_diag_config
  assert(ok, "lsp.setup() failed: " .. tostring(err))

  for _, server in ipairs({ "rust_analyzer", "gopls", "lua_ls", "ruff", "basedpyright", "qmlls" }) do
    assert(configured[server] ~= nil, "Missing LSP server config: " .. server)
  end
  assert(configured.rust_analyzer.settings["rust-analyzer"].check.command == "clippy",
    "rust-analyzer must use clippy")
  assert(enabled.rust_analyzer and enabled.ruff, "Available LSP executables must be enabled")
  assert(not enabled.gopls and not enabled.lua_ls and not enabled.basedpyright and not enabled.qmlls,
    "Missing LSP executables must not be enabled")
  assert(diag_opts and diag_opts.severity_sort == true, "Diagnostics must sort by severity")
  assert(diag_opts.signs.text[vim.diagnostic.severity.ERROR] == "E", "Diagnostic signs must use ASCII")

  local lsp_autocmds = vim.api.nvim_get_autocmds({ group = "DotfilesLsp", event = "LspAttach" })
  assert(#lsp_autocmds == 1, "LspAttach autocmd must be registered once")
  vim.g.mapleader = ","
  local buf = vim.api.nvim_get_current_buf()
  lsp_autocmds[1].callback({ buf = buf })
  local gd_map = vim.fn.maparg("gd", "n", false, true)
  assert(gd_map.buffer == 1 and type(gd_map.callback) == "function", "LspAttach must bind gd")
  local fmt_map = vim.fn.maparg(",lf", "n", false, true)
  assert(fmt_map.buffer == 1 and type(fmt_map.callback) == "function", "LspAttach must bind ,lf")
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
mapping(",td")()
assert(vim.deep_equal(table.remove(calls), { "inline" }))
print("Gitsigns mappings passed")
