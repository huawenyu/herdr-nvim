vim.o.hidden = false
edit("hn.txt")
local hn = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_lines(hn, 0, -1, false, { "a", "b", "c", "d", "e", "edited" })
check(vim.bo[hn].modified, "hn.txt should start out modified")

local P = require("herdr-nvim.picker")

-- other.txt is the first candidate, so <CR> opens it. hn.txt is only loaded,
-- never shown in a second window, and must keep its unsaved changes.
P.open({
  candidates = {
    { path = tmp("other.txt"), session = true },
    { path = tmp("hn.txt"), session = true },
  },
  cwd = TMP,
  max_files = 20,
}, { force_without_ui = true })
check(P.is_open() == true, "picker did not open")

vim.api.nvim_feedkeys(vim.api.nvim_replace_termcodes("<CR>", true, false, true), "x", false)
check(not P.is_open(), "picker still open after <CR>")
check(vim.fn.winnr("$") == 1, "picker split the window, winnr('$') = " .. vim.fn.winnr("$"))
check(vim.fn.expand("%:t") == "other.txt", "did not open other.txt: " .. vim.fn.expand("%:t"))
check(vim.fn.bufloaded(hn) == 1, "hn.txt buffer was unloaded")
check(vim.bo[hn].modified, "hn.txt buffer lost its unsaved changes")
pass("picker-modified-buffer")