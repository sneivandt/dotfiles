local plugins = {
  -- Core editing and Git commands
  { "tpope/vim-surround", event = "VeryLazy" },
  {
    "tpope/vim-fugitive",
    cmd = {
      "G", "Git", "Gdiffsplit", "Gread", "Gwrite", "Ggrep",
      "GMove", "GDelete", "GBrowse", "GRemove", "GRename", "Glgrep", "Gedit",
    },
  },
  {
    "tpope/vim-dispatch",
    cmd = { "Dispatch", "Make", "Focus", "Start", "Spawn" },
    keys = { { "<F5>", "<cmd>Dispatch<cr>" } },
  },

  -- File navigation and search
  {
    "junegunn/fzf.vim",
    dependencies = { "junegunn/fzf" },
    cmd = {
      "FzfFiles", "FzfGFiles", "FzfBuffers", "FzfRg", "FzfLines", "FzfBLines",
      "FzfTags", "FzfBTags", "FzfMarks", "FzfWindows", "FzfLocate", "FzfHistory",
      "FzfCommits", "FzfBCommits", "FzfCommands", "FzfMaps", "FzfHelptags", "FzfFiletypes",
    },
    keys = {
      { "<c-p>", "<cmd>FzfFiles<cr>" },
      { "<leader>.", "<cmd>FzfTags<cr>" },
      { "<leader>b", "<cmd>FzfBuffers<cr>" },
      { "<leader>/", "<cmd>FzfRg<cr>" },
    },
    init = function()
      vim.g.fzf_command_prefix = "Fzf"
      if (vim.env.FZF_DEFAULT_COMMAND or "") == "" and vim.fn.executable("rg") == 1 then
        vim.env.FZF_DEFAULT_COMMAND = 'rg --files --hidden --follow --glob "!.git"'
      end
      vim.g.fzf_colors = {
        fg = { "fg", "Normal" },
        bg = { "bg", "Normal" },
        hl = { "fg", "Comment" },
        ["fg+"] = { "fg", "CursorLine", "CursorColumn", "Normal" },
        ["bg+"] = { "bg", "CursorLine", "CursorColumn" },
        ["hl+"] = { "fg", "Statement" },
        info = { "fg", "PreProc" },
        border = { "fg", "Ignore" },
        prompt = { "fg", "Conditional" },
        pointer = { "fg", "Exception" },
        marker = { "fg", "Keyword" },
        spinner = { "fg", "Label" },
        header = { "fg", "Comment" },
      }
      vim.g.fzf_action = { ["ctrl-t"] = "tab split", ["ctrl-x"] = "split", ["ctrl-v"] = "vsplit" }
      vim.g.fzf_layout = { down = "~40%" }
      local group = vim.api.nvim_create_augroup("FzfAutoClose", { clear = true })
      vim.api.nvim_create_autocmd("FileType", {
        group = group,
        pattern = "fzf",
        callback = function(event)
          vim.api.nvim_create_autocmd("BufLeave", { group = group, buffer = event.buf, command = "close" })
        end,
      })
    end,
  },
  {
    "christoomey/vim-tmux-navigator",
    cmd = {
      "TmuxNavigateLeft", "TmuxNavigateDown", "TmuxNavigateUp",
      "TmuxNavigateRight", "TmuxNavigatePrevious", "TmuxNavigatorProcessList",
    },
    keys = {
      { "<c-h>", "<cmd>TmuxNavigateLeft<cr>" },
      { "<c-j>", "<cmd>TmuxNavigateDown<cr>" },
      { "<c-k>", "<cmd>TmuxNavigateUp<cr>" },
      { "<c-l>", "<cmd>TmuxNavigateRight<cr>" },
      { "<c-\\>", "<cmd>TmuxNavigatePrevious<cr>" },
    },
  },

  -- Editor enhancements
  {
    "junegunn/vim-easy-align",
    cmd = "EasyAlign",
    keys = {
      { "<Enter>", "<Plug>(EasyAlign)", mode = "x" },
      { "ga", "<Plug>(EasyAlign)", mode = "n" },
    },
  },
  { "thirtythreeforty/lessspace.vim", event = { "BufReadPre", "BufNewFile" } },

  -- Language support (Go formatting/tooling; syntax & indent use Tree-sitter)
  {
    "fatih/vim-go",
    ft = "go",
    init = function()
      vim.g.go_version_warning = 0
      vim.g.go_template_autocreate = 0
      -- Native Neovim LSP handles completion and navigation.
      vim.g.go_gopls_enabled = 0
      vim.g.go_def_mapping_enabled = 0
      vim.g.go_doc_keywordprg_enabled = 0
      vim.g.go_code_completion_enabled = 0
      vim.g.go_fmt_autosave = 1
      vim.g.go_fmt_command = vim.fn.executable("goimports") == 1 and "goimports" or "gofmt"
      vim.g.go_term_mode = "split"
    end,
  },

  -- Color scheme
  {
    "folke/tokyonight.nvim",
    lazy = false,
    priority = 1000,
    config = function()
      vim.cmd("colorscheme tokyonight-night")
      vim.cmd("highlight CursorLine guibg=#24283b ctermbg=235")
      vim.cmd("highlight CursorLineNr guifg=#7aa2f7 gui=bold ctermfg=4")
      vim.cmd("highlight LineNr guifg=#565f89 ctermfg=239")
      vim.cmd("highlight SignColumn guibg=#1a1b26 ctermbg=234")
      vim.cmd("highlight VertSplit guifg=#414868 guibg=#1a1b26 ctermfg=239 ctermbg=234")
      vim.cmd("highlight WinSeparator guifg=#414868 guibg=#1a1b26 ctermfg=239 ctermbg=234")
    end,
  },

  -- Neovim-specific plugins
  {
    "nvim-tree/nvim-tree.lua",
    cmd = { "NvimTreeToggle", "NvimTreeOpen", "NvimTreeFocus", "NvimTreeFindFile", "NvimTreeClose" },
    config = function()
      require("nvim-tree").setup({
        disable_netrw = true,
        hijack_netrw = true,
        view = {
          width = 30,
          side = "right",
        },
        renderer = {
          icons = {
            show = {
              file = false,
              folder = false,
              folder_arrow = true,
              git = false,
            },
            glyphs = {
              folder = {
                arrow_closed = "+",
                arrow_open = "-",
              },
            },
          },
        },
        filters = {
          dotfiles = false,
        },
      })
    end,
  },

  {
    "nvim-lualine/lualine.nvim",
    lazy = false,
    config = function()
      require("lualine").setup({
        options = {
          theme = "tokyonight",
          component_separators = { left = "|", right = "|" },
          section_separators = { left = "", right = "" },
          globalstatus = true,
          icons_enabled = false,
        },
        sections = {
          lualine_a = { "mode" },
          lualine_b = { "branch", "diff", "diagnostics" },
          lualine_c = { { "filename", path = 1 } },
          lualine_x = { "encoding", "fileformat" },
          lualine_y = { "filetype" },
          lualine_z = { "location" }
        },
        tabline = {
          lualine_a = {},
          lualine_b = {},
          lualine_c = { { "tabs", mode = 1, path = 3, max_length = function() return vim.o.columns end } },
          lualine_x = {},
          lualine_y = {},
          lualine_z = {}
        },
      })
    end,
  },

  {
    "nvim-treesitter/nvim-treesitter",
    lazy = false,
    build = ":TSUpdate",
    config = function()
      local treesitter = require("nvim-treesitter")
      local parsers = {
        "python", "javascript", "typescript", "lua", "vim", "vimdoc",
        "rust", "go", "c", "cpp", "java", "haskell", "bash",
        "json", "yaml", "toml", "markdown", "markdown_inline",
        "qmljs", "powershell", "dockerfile", "diff", "gitcommit",
      }
      if vim.treesitter and vim.treesitter.language and vim.treesitter.language.register then
        vim.treesitter.language.register("bash", "sh")
        vim.treesitter.language.register("json", "jsonc")
        vim.treesitter.language.register("qmljs", "qml")
        vim.treesitter.language.register("powershell", "ps1")
      end
      vim.api.nvim_create_user_command("TSInstallConfigured", function()
        treesitter.install(parsers)
      end, { desc = "Install configured Tree-sitter parsers" })

      local group = vim.api.nvim_create_augroup("TreesitterConfig", { clear = true })
      vim.api.nvim_create_autocmd("FileType", {
        group = group,
        pattern = {
          "python", "javascript", "typescript", "lua", "vim", "vimdoc", "help",
          "rust", "go", "c", "cpp", "java", "haskell", "bash", "sh",
          "json", "jsonc", "yaml", "toml", "markdown",
          "qml", "qmljs", "ps1", "dockerfile", "diff", "gitcommit",
        },
        callback = function(args)
          if not vim.api.nvim_buf_is_valid(args.buf) or not vim.treesitter then
            return
          end
          local lang = vim.treesitter.language and vim.treesitter.language.get_lang
            and vim.treesitter.language.get_lang(vim.bo[args.buf].filetype)
          if not lang then
            return
          end
          if vim.treesitter.language.add then
            local parser_ok, loaded = pcall(vim.treesitter.language.add, lang)
            if not parser_ok or not loaded then
              return
            end
          end
          if vim.treesitter.query and vim.treesitter.query.get then
            local hl_ok, highlights = pcall(vim.treesitter.query.get, lang, "highlights")
            if not hl_ok or not highlights then
              return
            end
          end
          if not pcall(vim.treesitter.start, args.buf, lang) then
            return
          end
          if vim.treesitter.query and vim.treesitter.query.get then
            local indent_ok, indents = pcall(vim.treesitter.query.get, lang, "indents")
            if indent_ok and indents then
              vim.bo[args.buf].indentexpr = "v:lua.require'nvim-treesitter'.indentexpr()"
            end
          end
        end,
      })
    end,
  },

  -- Modern indent guides
  {
    "lukas-reineke/indent-blankline.nvim",
    event = { "BufReadPost", "BufNewFile" },
    main = "ibl",
    config = function()
      require("ibl").setup({
        indent = {
          char = "|",
          tab_char = "|",
        },
        scope = {
          enabled = true,
          show_start = false,
          show_end = false,
        },
        exclude = {
          filetypes = {
            "help",
            "lazy",
            "NvimTree",
          },
        },
      })
    end,
  },

  -- Git integration with inline blame and signs
  {
    "lewis6991/gitsigns.nvim",
    event = { "BufReadPre", "BufNewFile" },
    config = function()
      require("gitsigns").setup({
        signs = {
          add          = { text = "+" },
          change       = { text = "~" },
          delete       = { text = "_" },
          topdelete    = { text = "-" },
          changedelete = { text = "~" },
          untracked    = { text = "|" },
        },
        signcolumn = true,
        numhl = false,
        linehl = false,
        word_diff = false,
        watch_gitdir = {
          follow_files = true
        },
        current_line_blame = false,
        current_line_blame_opts = {
          virt_text = true,
          virt_text_pos = "eol",
          delay = 1000,
        },
        on_attach = function(bufnr)
          local gs = package.loaded.gitsigns

          local function map(mode, l, r, opts)
            opts = opts or {}
            opts.buffer = bufnr
            vim.keymap.set(mode, l, r, opts)
          end

          -- Navigation
          map("n", "]c", function()
            if vim.wo.diff then return "]c" end
            vim.schedule(function() gs.nav_hunk("next") end)
            return "<Ignore>"
          end, {expr = true})

          map("n", "[c", function()
            if vim.wo.diff then return "[c" end
            vim.schedule(function() gs.nav_hunk("prev") end)
            return "<Ignore>"
          end, {expr = true})

          -- Actions
          map("n", "<leader>hs", gs.stage_hunk)
          map("n", "<leader>hr", gs.reset_hunk)
          map("x", "<leader>hs", function() gs.stage_hunk {vim.fn.line("."), vim.fn.line("v")} end)
          map("x", "<leader>hr", function() gs.reset_hunk {vim.fn.line("."), vim.fn.line("v")} end)
          map("n", "<leader>hS", gs.stage_buffer)
          -- stage_hunk toggles the hunk under the cursor, including staged hunks.
          map("n", "<leader>hu", gs.stage_hunk)
          map("n", "<leader>hR", gs.reset_buffer)
          map("n", "<leader>hp", gs.preview_hunk)
          map("n", "<leader>hb", function() gs.blame_line{full=true} end)
          map("n", "<leader>hB", gs.toggle_current_line_blame)
          map("n", "<leader>hd", gs.diffthis)
          map("n", "<leader>hD", function() gs.diffthis("~") end)
          -- Preview only the current hunk inline; moving the cursor closes it.
          map("n", "<leader>hi", gs.preview_hunk_inline)
        end
      })
    end,
  },
}

local options = {
  -- Lazy.nvim configuration options
  defaults = {
    lazy = true, -- Lazy-load plugins by default; eager plugins opt in explicitly
  },
  install = {
    missing = true, -- Auto-install missing plugins
  },
  performance = {
    rtp = {
      disabled_plugins = {
        "gzip",
        "netrw",
        "netrwPlugin",
        "tarPlugin",
        "tohtml",
        "tutor",
        "zipPlugin",
      },
    },
  },
}

return { plugins = plugins, options = options }
